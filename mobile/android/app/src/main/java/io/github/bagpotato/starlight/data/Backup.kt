package io.github.bagpotato.starlight.data

import org.json.JSONArray
import org.json.JSONObject

/**
 * Backup in the desktop `ExportBundle` format (`crates/sl-core/src/export.rs`,
 * version 1), so a file moves between Starlight for desktop and Android.
 *
 * Like on desktop the bundle holds spaces, cards and layouts only: never
 * history, cookies or downloads, and private spaces are never exported.
 *
 * Mobile sizes map onto the desktop `sm` breakpoint (4 columns): a mobile cell
 * is 2×2 desktop cells. Desktop derives its other breakpoints from `sm`.
 */
object Backup {
    const val VERSION = 1
    const val MAX_BYTES = 32 * 1024 * 1024
    private const val SM_COLS = 4
    private const val MAX_SPACES = 256
    private const val MAX_CARDS = 10_000

    data class ImportResult(val spaces: List<Space>, val skippedCards: Int)

    fun export(state: AppState): String {
        val spaces = state.spaces.filterNot { it.private }
        val root = JSONObject()
        root.put("version", VERSION)
        root.put("exportedAt", System.currentTimeMillis())
        root.put("spaces", JSONArray(spaces.mapIndexed { i, sp ->
            JSONObject().put("id", sp.id).put("name", sp.name.take(64)).put("accent", accentHex(sp.accent)).put("order", i)
        }))
        val cards = JSONArray()
        val layouts = JSONArray()
        for (sp in spaces) {
            for (c in sp.cards) cards.put(JSONObject().put("spaceId", sp.id).put("card", exportCard(c, sp)))
            layouts.put(
                JSONObject().put("spaceId", sp.id).put("breakpoint", "sm")
                    .put("items", JSONArray(pack(sp.gridCards, SM_COLS / 2).map { (card, x, y) -> layoutItem(card, x, y) })),
            )
        }
        root.put("cards", cards)
        root.put("layouts", layouts)
        root.put("widgetSettings", JSONObject())
        return root.toString(2)
    }

    private fun exportCard(c: Card, sp: Space): JSONObject = when (c.kind) {
        CardKind.WEB -> JSONObject().apply {
            put("kind", "web"); put("id", c.id); put("url", c.url)
            if (c.title.isNotBlank()) put("title", c.title.take(512))
            if (c.pill.isNotBlank()) put("pill", c.pill)
            if (c.muted) put("muted", true)
        }
        CardKind.WIDGET -> JSONObject().apply {
            put("kind", "widget"); put("id", c.id); put("widgetId", c.widget!!.id)
            put("instanceSettings", runCatching { JSONObject(c.widgetData) }.getOrDefault(JSONObject()))
            if (c.pill.isNotBlank()) put("pill", c.pill)
        }
        CardKind.GROUP -> JSONObject().apply {
            put("kind", "group"); put("id", c.id); put("title", c.title.ifBlank { "Grupo" })
            put("childLayout", JSONArray(pack(sp.children(c.id), SM_COLS / 2).map { (card, x, y) -> layoutItem(card, x, y) }))
        }
    }

    private fun layoutItem(card: Card, x: Int, y: Int) =
        JSONObject().put("i", card.id).put("x", x * 2).put("y", y * 2).put("w", card.size.w * 2).put("h", card.size.h * 2)

    /** Imports a desktop or mobile bundle. Ids are regenerated; unknown widgets are skipped. */
    fun import(json: String): ImportResult {
        require(json.length <= MAX_BYTES) { "El archivo es demasiado grande" }
        val root = JSONObject(json)
        val version = root.optInt("version", 0)
        require(version in 1..VERSION) { "Versión de copia no compatible ($version)" }
        val rawSpaces = root.optJSONArray("spaces").objects()
        val rawCards = root.optJSONArray("cards").objects()
        require(rawSpaces.size <= MAX_SPACES && rawCards.size <= MAX_CARDS) { "Demasiados espacios o tarjetas" }
        val widgetState = root.optJSONObject("widgetSettings") ?: JSONObject()

        // Layout per space: prefer sm (closest to mobile), then any.
        val layouts = HashMap<String, Pair<Int, List<JSONObject>>>()
        val bpCols = mapOf("sm" to 4, "md" to 6, "lg" to 8, "xl" to 12)
        val bpRank = listOf("sm", "md", "lg", "xl")
        for (l in root.optJSONArray("layouts").objects()) {
            val sid = l.optString("spaceId")
            val bp = l.optString("breakpoint")
            val cols = bpCols[bp] ?: continue
            val prev = layouts[sid]
            val prevRank = prev?.let { p -> bpRank.indexOf(bpCols.entries.first { it.value == p.first }.key) } ?: Int.MAX_VALUE
            if (bpRank.indexOf(bp) < prevRank) layouts[sid] = cols to l.optJSONArray("items").objects()
        }

        var skipped = 0
        val ordered = rawSpaces.sortedBy { it.optInt("order") }
        val spaces = ordered.mapIndexed { idx, s ->
            val sid = s.getString("id")
            val idMap = HashMap<String, String>()
            val cards = ArrayList<Card>()
            val groupChildren = HashMap<String, List<JSONObject>>()
            for (entry in rawCards.filter { it.optString("spaceId") == sid }) {
                val c = entry.optJSONObject("card") ?: continue
                val oldId = c.optString("id")
                val id = newId()
                val card = when (c.optString("kind")) {
                    "web" -> {
                        val url = c.optString("url")
                        if (!url.startsWith("https://") && !url.startsWith("http://")) null
                        else Card(id = id, url = url, title = c.optString("title"), pill = c.optString("pill"), muted = c.optBoolean("muted"))
                    }
                    "widget" -> WidgetType.byId(c.optString("widgetId"))?.let { type ->
                        val data = c.optJSONObject("instanceSettings") ?: JSONObject()
                        widgetState.optJSONObject(oldId)?.let { st -> st.keys().forEach { k -> data.put(k, st.get(k)) } }
                        Card(id = id, kind = CardKind.WIDGET, widget = type, title = type.label, pill = c.optString("pill").ifBlank { type.defaultPill }, widgetData = data.toString())
                    }
                    "group" -> {
                        groupChildren[oldId] = c.optJSONArray("childLayout").objects()
                        Card(id = id, kind = CardKind.GROUP, title = c.optString("title", "Grupo"))
                    }
                    else -> null
                }
                if (card == null) { skipped++; continue }
                idMap[oldId] = id
                cards += card
            }
            // Sizes and order from the layout; group children from childLayout.
            val (cols, items) = layouts[sid] ?: (4 to emptyList())
            val sized = HashMap<String, Pair<CardSize, Int>>()
            fun place(list: List<JSONObject>, colCount: Int) {
                list.sortedWith(compareBy({ it.optInt("y") }, { it.optInt("x") })).forEachIndexed { order, it ->
                    val newId = idMap[it.optString("i")] ?: return@forEachIndexed
                    sized[newId] = sizeFor(it.optInt("w"), it.optInt("h"), colCount) to order
                }
            }
            place(items, cols)
            val parentOf = HashMap<String, String>()
            groupChildren.forEach { (oldGroup, children) ->
                val gid = idMap[oldGroup] ?: return@forEach
                place(children, cols)
                children.forEach { ch -> idMap[ch.optString("i")]?.let { parentOf[it] = gid } }
            }
            val finalCards = cards
                .map { c -> c.copy(size = sized[c.id]?.first ?: c.widget?.defaultSize ?: c.size, groupId = parentOf[c.id]) }
                .sortedBy { sized[it.id]?.second ?: Int.MAX_VALUE }
            Space(
                name = s.optString("name", "Espacio").take(64),
                accent = parseAccent(s.optString("accent")) ?: ACCENTS[idx % ACCENTS.size],
                cards = finalCards,
            )
        }
        return ImportResult(spaces, skipped)
    }

    /** Desktop item width/height (on a grid of [cols]) → mobile size. */
    private fun sizeFor(w: Int, h: Int, cols: Int): CardSize {
        val wide = w * 2 > cols          // more than half the row
        val tall = h >= 3
        return when {
            wide && tall -> CardSize.S2x2
            wide -> CardSize.S2x1
            tall && w * 4 >= cols * 2 -> CardSize.S2x2
            else -> CardSize.S1x1
        }
    }
}

/** A card placed at cell ([Triple.second], [Triple.third]). */
typealias Placement = Triple<Card, Int, Int>

/**
 * Dense row-major packing (first free slot that fits), the same idea as the
 * desktop compactor. Returns positions in cells for a grid of [cols] columns.
 */
fun pack(cards: List<Card>, cols: Int): List<Placement> {
    val occupied = HashSet<Long>()
    fun key(x: Int, y: Int) = (y.toLong() shl 16) or x.toLong()
    fun fits(x: Int, y: Int, w: Int, h: Int): Boolean {
        if (x + w > cols) return false
        for (dy in 0 until h) for (dx in 0 until w) if (key(x + dx, y + dy) in occupied) return false
        return true
    }
    val out = ArrayList<Placement>(cards.size)
    for (card in cards) {
        val w = card.size.w.coerceAtMost(cols)
        val h = card.size.h
        var y = 0
        var placed = false
        while (!placed) {
            for (x in 0..(cols - w)) {
                if (fits(x, y, w, h)) {
                    for (dy in 0 until h) for (dx in 0 until w) occupied += key(x + dx, y + dy)
                    out += Triple(card, x, y)
                    placed = true
                    break
                }
            }
            y++
        }
    }
    return out
}
