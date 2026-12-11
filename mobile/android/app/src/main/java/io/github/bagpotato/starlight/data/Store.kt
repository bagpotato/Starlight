package io.github.bagpotato.starlight.data

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.update
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

private const val MAX_HISTORY = 500
private const val FORMAT_VERSION = 2

/** What [StarlightStore.removeCard] took out, so a snackbar can put it back. */
data class RemovedCard(val spaceId: String, val index: Int, val card: Card, val children: List<String>)

/**
 * Single source of truth for spaces, cards, library and settings.
 *
 * Persisted as JSON (atomic, debounced). Private spaces keep their definition but
 * never their cards, and never write history: they come back empty on the next
 * launch, like desktop InPrivate spaces.
 */
@OptIn(FlowPreview::class)
class StarlightStore(context: Context, scope: CoroutineScope) {

    private val file = AtomicFile(File(context.filesDir, "starlight-state.json"))
    private val _state = MutableStateFlow(load())
    val state: StateFlow<AppState> = _state
    val current: AppState get() = _state.value

    init {
        _state.drop(1).debounce(400).onEach { save(it) }
            .launchIn(CoroutineScope(scope.coroutineContext + Dispatchers.IO))
    }

    // --- Spaces -------------------------------------------------------------

    fun setActiveSpace(id: String) = _state.update { s -> if (s.spaces.any { it.id == id }) s.copy(activeSpaceId = id) else s }

    /** Moves to the next/previous space, wrapping around. */
    fun cycleSpace(delta: Int) = _state.update { s ->
        val i = s.spaces.indexOfFirst { it.id == s.activeSpaceId }
        val n = s.spaces.size
        s.copy(activeSpaceId = s.spaces[((i + delta) % n + n) % n].id)
    }

    fun addSpace(name: String, accent: Long, private: Boolean): Space {
        val space = Space(
            name = name.ifBlank { if (private) "Privado" else "Espacio" },
            accent = if (private) PRIVATE_ACCENT else accent,
            private = private,
        )
        _state.update { it.copy(spaces = it.spaces + space, activeSpaceId = space.id) }
        return space
    }

    fun updateSpace(id: String, name: String, accent: Long) = _state.update { s ->
        s.copy(spaces = s.spaces.map { if (it.id == id) it.copy(name = name.ifBlank { it.name }, accent = accent) else it })
    }

    /** Removes a space; returns its card ids so the web engine can drop their views. */
    fun removeSpace(id: String): List<String> {
        var removed = emptyList<String>()
        _state.update { s ->
            if (s.spaces.size <= 1) return@update s
            val idx = s.spaces.indexOfFirst { it.id == id }
            if (idx < 0) return@update s
            removed = s.spaces[idx].cards.map { it.id }
            val rest = s.spaces.filterNot { it.id == id }
            val active = if (s.activeSpaceId == id) rest[(idx - 1).coerceAtLeast(0)].id else s.activeSpaceId
            s.copy(spaces = rest, activeSpaceId = active)
        }
        return removed
    }

    // --- Cards --------------------------------------------------------------

    fun addWebCard(spaceId: String, url: String, size: CardSize = CardSize.S1x1): Card {
        val card = Card(url = url, size = size, desktopMode = current.settings.desktopByDefault)
        updateCards(spaceId) { insertAfterPinned(it, card) }
        return card
    }

    fun addWidget(spaceId: String, type: WidgetType, data: String = defaultWidgetData(type)): Card {
        val card = Card(kind = CardKind.WIDGET, widget = type, title = type.label, pill = type.defaultPill, size = type.defaultSize, widgetData = data)
        updateCards(spaceId) { insertAfterPinned(it, card) }
        return card
    }

    fun addGroup(spaceId: String, title: String): Card {
        val card = Card(kind = CardKind.GROUP, title = title.ifBlank { "Grupo" }, size = CardSize.S2x2)
        updateCards(spaceId) { insertAfterPinned(it, card) }
        return card
    }

    private fun insertAfterPinned(list: List<Card>, card: Card): List<Card> {
        val at = list.indexOfFirst { !it.pinned }.let { if (it < 0) list.size else it }
        return list.toMutableList().apply { add(at, card) }
    }

    fun updateCardPage(cardId: String, url: String, title: String) = updateCard(cardId) {
        it.copy(url = url, title = title.ifBlank { it.title })
    }

    fun setCardSize(cardId: String, size: CardSize) = updateCard(cardId) { it.copy(size = size) }
    fun cycleCardSize(cardId: String) = updateCard(cardId) { it.copy(size = CardSize.entries[(it.size.ordinal + 1) % CardSize.entries.size]) }
    fun setPinned(cardId: String, pinned: Boolean) = updateCard(cardId) { it.copy(pinned = pinned) }
    fun setDesktopMode(cardId: String, enabled: Boolean) = updateCard(cardId) { it.copy(desktopMode = enabled) }
    fun setMuted(cardId: String, muted: Boolean) = updateCard(cardId) { it.copy(muted = muted) }
    fun setWidgetData(cardId: String, json: String) = updateCard(cardId) { it.copy(widgetData = json) }
    fun renameCard(cardId: String, title: String, pill: String) = updateCard(cardId) {
        it.copy(title = title.trim().ifBlank { it.title }, pill = pill.trim().take(24))
    }

    /** Drag-to-reorder: puts [cardId] where [targetId] is in the space's list. */
    fun moveCardTo(cardId: String, targetId: String) = _state.update { s ->
        s.copy(spaces = s.spaces.map { space ->
            val from = space.cards.indexOfFirst { it.id == cardId }
            val to = space.cards.indexOfFirst { it.id == targetId }
            if (from < 0 || to < 0 || from == to) return@map space
            val list = space.cards.toMutableList()
            list.add(to, list.removeAt(from))
            space.copy(cards = list)
        })
    }

    /**
     * Moves a card (with its group children) to another space. Moving between a
     * public and a private space is refused: private sessions must not leak out,
     * and public cards must not lose their state silently.
     */
    fun moveCardToSpace(cardId: String, targetSpaceId: String): Boolean {
        val s = current
        val (from, card) = s.findCard(cardId) ?: return false
        val target = s.spaces.firstOrNull { it.id == targetSpaceId } ?: return false
        if (from.id == target.id || from.private != target.private) return false
        val moving = listOf(card.copy(groupId = null)) + from.children(card.id)
        val ids = moving.map { it.id }.toSet()
        _state.update { st ->
            st.copy(spaces = st.spaces.map { sp ->
                when (sp.id) {
                    from.id -> sp.copy(cards = sp.cards.filterNot { it.id in ids })
                    target.id -> sp.copy(cards = insertAfterPinned(sp.cards, moving.first()) + moving.drop(1))
                    else -> sp
                }
            })
        }
        return true
    }

    fun setGroup(cardId: String, groupId: String?) = updateCard(cardId) { if (it.isGroup) it else it.copy(groupId = groupId) }

    /** Removes a card. A group's children go back onto the grid. */
    fun removeCard(cardId: String): RemovedCard? {
        val (space, card) = current.findCard(cardId) ?: return null
        val index = space.cards.indexOfFirst { it.id == cardId }
        val children = if (card.isGroup) space.children(cardId).map { it.id } else emptyList()
        _state.update { s ->
            s.copy(spaces = s.spaces.map { sp ->
                if (sp.id != space.id) sp
                else sp.copy(cards = sp.cards.filterNot { it.id == cardId }.map { if (it.groupId == cardId) it.copy(groupId = null) else it })
            })
        }
        return RemovedCard(space.id, index, card, children)
    }

    fun restoreCard(removed: RemovedCard) = _state.update { s ->
        s.copy(spaces = s.spaces.map { sp ->
            if (sp.id != removed.spaceId || sp.cards.any { it.id == removed.card.id }) return@map sp
            val list = sp.cards.map { if (it.id in removed.children) it.copy(groupId = removed.card.id) else it }.toMutableList()
            list.add(removed.index.coerceIn(0, list.size), removed.card)
            sp.copy(cards = list)
        })
    }

    private fun updateCard(cardId: String, f: (Card) -> Card) = _state.update { s ->
        s.copy(spaces = s.spaces.map { sp ->
            if (sp.cards.none { it.id == cardId }) sp else sp.copy(cards = sp.cards.map { if (it.id == cardId) f(it) else it })
        })
    }

    private fun updateCards(spaceId: String, f: (List<Card>) -> List<Card>) = _state.update { s ->
        s.copy(spaces = s.spaces.map { if (it.id == spaceId) it.copy(cards = f(it.cards)) else it })
    }

    /** Appends imported spaces (from a desktop or mobile backup). */
    fun importSpaces(spaces: List<Space>) = _state.update { s -> s.copy(spaces = s.spaces + spaces) }

    // --- Library ------------------------------------------------------------

    fun toggleBookmark(url: String, title: String) = _state.update { s ->
        if (s.isBookmarked(url)) s.copy(bookmarks = s.bookmarks.filterNot { it.url == url })
        else s.copy(bookmarks = listOf(Bookmark(url, title.ifBlank { url }, System.currentTimeMillis())) + s.bookmarks)
    }

    fun addBookmark(url: String, title: String) = _state.update { s ->
        if (s.isBookmarked(url)) s else s.copy(bookmarks = listOf(Bookmark(url, title.ifBlank { url }, System.currentTimeMillis())) + s.bookmarks)
    }

    fun setBookmarkPinned(url: String, pinned: Boolean) = _state.update { s ->
        s.copy(bookmarks = s.bookmarks.map { if (it.url == url) it.copy(pinned = pinned) else it })
    }

    /** Returns the removed bookmark and its position, for undo. */
    fun removeBookmark(url: String): Pair<Int, Bookmark>? {
        val i = current.bookmarks.indexOfFirst { it.url == url }
        if (i < 0) return null
        val b = current.bookmarks[i]
        _state.update { s -> s.copy(bookmarks = s.bookmarks.filterNot { it.url == url }) }
        return i to b
    }

    fun restoreBookmark(index: Int, b: Bookmark) = _state.update { s ->
        if (s.isBookmarked(b.url)) s else s.copy(bookmarks = s.bookmarks.toMutableList().apply { add(index.coerceIn(0, size), b) })
    }

    fun recordVisit(url: String, title: String) {
        if (!url.startsWith("http")) return
        _state.update { s ->
            val head = s.history.firstOrNull()
            val entry = HistoryEntry(url, title.ifBlank { url }, System.currentTimeMillis())
            val rest = if (head?.url == url) s.history.drop(1) else s.history
            s.copy(history = (listOf(entry) + rest).take(MAX_HISTORY))
        }
    }

    fun removeHistory(entry: HistoryEntry): Int {
        val i = current.history.indexOf(entry)
        _state.update { s -> s.copy(history = s.history.filterNot { it == entry }) }
        return i
    }

    fun restoreHistory(index: Int, entry: HistoryEntry) = _state.update { s ->
        s.copy(history = s.history.toMutableList().apply { add(index.coerceIn(0, size), entry) })
    }

    /** Undoes [recordVisit] for a page whose main document failed to load. */
    fun dropFailedVisit(url: String) = _state.update { s ->
        if (s.history.firstOrNull()?.url == url) s.copy(history = s.history.drop(1)) else s
    }

    fun clearHistory() = _state.update { it.copy(history = emptyList()) }

    fun addDownload(d: DownloadEntry) = _state.update { it.copy(downloads = listOf(d) + it.downloads) }

    fun removeDownload(systemId: Long): Pair<Int, DownloadEntry>? {
        val i = current.downloads.indexOfFirst { it.systemId == systemId }
        if (i < 0) return null
        val d = current.downloads[i]
        _state.update { s -> s.copy(downloads = s.downloads.filterNot { it.systemId == systemId }) }
        return i to d
    }

    fun restoreDownload(index: Int, d: DownloadEntry) = _state.update { s ->
        s.copy(downloads = s.downloads.toMutableList().apply { add(index.coerceIn(0, size), d) })
    }

    fun updateSettings(f: (Settings) -> Settings) = _state.update { it.copy(settings = f(it.settings)) }

    // --- Persistence --------------------------------------------------------

    private fun load(): AppState = try {
        if (!file.baseFile.exists()) AppState.firstRun()
        else decode(JSONObject(String(file.readFully(), Charsets.UTF_8)))
    } catch (e: Exception) {
        Log.w("Starlight", "State unreadable, starting fresh", e)
        AppState.firstRun()
    }

    private fun save(state: AppState) {
        val out = file.startWrite()
        try {
            out.write(encode(state).toString().toByteArray(Charsets.UTF_8))
            file.finishWrite(out)
        } catch (e: Exception) {
            file.failWrite(out)
            Log.w("Starlight", "Could not save state", e)
        }
    }

    private fun encode(s: AppState) = JSONObject().apply {
        put("version", FORMAT_VERSION)
        put("activeSpaceId", s.activeSpaceId)
        put("spaces", JSONArray(s.spaces.map { sp ->
            JSONObject().apply {
                put("id", sp.id); put("name", sp.name); put("accent", accentHex(sp.accent)); put("private", sp.private)
                put("cards", JSONArray(if (sp.private) emptyList() else sp.cards.map(::encodeCard)))
            }
        }))
        put("bookmarks", JSONArray(s.bookmarks.map { JSONObject().put("url", it.url).put("title", it.title).put("at", it.addedAt).put("pinned", it.pinned) }))
        put("history", JSONArray(s.history.map { JSONObject().put("url", it.url).put("title", it.title).put("at", it.visitedAt) }))
        put("downloads", JSONArray(s.downloads.map {
            JSONObject().put("id", it.systemId).put("title", it.title).put("url", it.url).put("mime", it.mime ?: "").put("at", it.startedAt)
        }))
        put("settings", JSONObject().apply {
            val st = s.settings
            put("searchEngine", st.searchEngine); put("adblock", st.adblock); put("starfield", st.starfield)
            put("theme", st.theme.name); put("ai", st.aiProvider.name); put("desktopByDefault", st.desktopByDefault)
        })
    }

    private fun encodeCard(c: Card) = JSONObject().apply {
        put("id", c.id); put("kind", c.kind.name); put("url", c.url); put("title", c.title); put("pill", c.pill)
        put("size", c.size.name); put("pinned", c.pinned); put("desktop", c.desktopMode); put("muted", c.muted)
        c.widget?.let { put("widget", it.id) }
        put("widgetData", c.widgetData)
        c.groupId?.let { put("groupId", it) }
    }

    private fun decodeCard(c: JSONObject): Card? {
        val kind = runCatching { CardKind.valueOf(c.optString("kind", "WEB")) }.getOrDefault(CardKind.WEB)
        val widget = WidgetType.byId(c.optString("widget"))
        if (kind == CardKind.WIDGET && widget == null) return null
        return Card(
            id = c.getString("id"),
            kind = kind,
            url = c.optString("url"),
            title = c.optString("title"),
            pill = c.optString("pill"),
            size = CardSize.parse(c.optString("size")),
            pinned = c.optBoolean("pinned"),
            desktopMode = c.optBoolean("desktop"),
            muted = c.optBoolean("muted"),
            widget = widget,
            widgetData = c.optString("widgetData", "{}"),
            groupId = c.optString("groupId").ifBlank { null },
        )
    }

    private fun decode(o: JSONObject): AppState {
        val spaces = o.getJSONArray("spaces").objects().mapIndexed { i, sp ->
            val private = sp.optBoolean("private")
            Space(
                id = sp.getString("id"),
                name = sp.getString("name"),
                accent = parseAccent(sp.optString("accent")) ?: if (private) PRIVATE_ACCENT else ACCENTS[i % ACCENTS.size],
                private = private,
                cards = sp.optJSONArray("cards").objects().mapNotNull(::decodeCard),
            )
        }.ifEmpty { return AppState.firstRun() }
        val st = o.optJSONObject("settings") ?: JSONObject()
        val active = o.optString("activeSpaceId").takeIf { id -> spaces.any { it.id == id } } ?: spaces.first().id
        return AppState(
            spaces = spaces,
            activeSpaceId = active,
            bookmarks = o.optJSONArray("bookmarks").objects().map {
                Bookmark(it.getString("url"), it.optString("title"), it.optLong("at"), it.optBoolean("pinned"))
            },
            history = o.optJSONArray("history").objects().map { HistoryEntry(it.getString("url"), it.optString("title"), it.optLong("at")) },
            downloads = o.optJSONArray("downloads").objects().map {
                DownloadEntry(it.getLong("id"), it.optString("title"), it.optString("url"), it.optString("mime").ifBlank { null }, it.optLong("at"))
            },
            settings = Settings(
                searchEngine = st.optString("searchEngine", "duckduckgo"),
                adblock = st.optBoolean("adblock", true),
                starfield = st.optBoolean("starfield", true),
                theme = runCatching { ThemeMode.valueOf(st.optString("theme")) }.getOrDefault(ThemeMode.SYSTEM),
                aiProvider = runCatching { AiProvider.valueOf(st.optString("ai")) }.getOrDefault(AiProvider.CLAUDE),
                desktopByDefault = st.optBoolean("desktopByDefault"),
            ),
        )
    }
}

fun JSONArray?.objects(): List<JSONObject> =
    if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }

fun defaultWidgetData(type: WidgetType): String = when (type) {
    WidgetType.CLOCK -> "{}"
    WidgetType.WEATHER -> """{"city":"Madrid","latitude":40.4168,"longitude":-3.7038,"units":"C"}"""
    WidgetType.TASKS -> """{"items":[]}"""
    WidgetType.NOTES -> """{"text":""}"""
    WidgetType.RSS -> """{"feed":"https://hnrss.org/frontpage","maxItems":10}"""
}
