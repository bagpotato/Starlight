package io.github.bagpotato.starlight.data

import java.util.UUID

/**
 * Card footprint on the mobile `xs` grid (2 columns in portrait, 4 on `sm`).
 * Widths and heights are in grid cells; a cell is square.
 */
enum class CardSize(val w: Int, val h: Int, val label: String) {
    S1x1(1, 1, "1×1"),
    S2x1(2, 1, "2×1"),
    S2x2(2, 2, "2×2");

    companion object {
        fun parse(raw: String?): CardSize = when (raw) {
            // Names from the first mobile build.
            "SMALL", "TALL" -> S1x1
            "WIDE" -> S2x1
            "LARGE" -> S2x2
            else -> entries.firstOrNull { it.name == raw } ?: S1x1
        }
    }
}

enum class CardKind { WEB, WIDGET, GROUP }

/**
 * Widget types available on mobile. [id] is the desktop package id, so a backup
 * moves between both apps unchanged.
 */
enum class WidgetType(val id: String, val label: String, val defaultPill: String, val defaultSize: CardSize) {
    CLOCK("clock-world", "Reloj", "Local", CardSize.S1x1),
    WEATHER("starlight.builtin.tiempo", "Clima", "Madrid", CardSize.S1x1),
    TASKS("tasks-checklist", "Tareas", "Widget", CardSize.S2x2),
    NOTES("notes-pad", "Notas", "Borrador", CardSize.S1x1),
    RSS("dev.starlight.rss", "RSS", "Titulares", CardSize.S2x2);

    companion object {
        fun byId(id: String?): WidgetType? = entries.firstOrNull { it.id == id }
    }
}

data class Card(
    val id: String = newId(),
    val kind: CardKind = CardKind.WEB,
    val url: String = "",
    val title: String = "",
    val pill: String = "",
    val size: CardSize = CardSize.S1x1,
    val pinned: Boolean = false,
    val desktopMode: Boolean = false,
    val muted: Boolean = false,
    /** Widget type for [CardKind.WIDGET]. */
    val widget: WidgetType? = null,
    /** Widget instance settings as a JSON object string (desktop `instanceSettings`). */
    val widgetData: String = "{}",
    /** Group this card sits in, or null when it is on the grid itself. */
    val groupId: String? = null,
) {
    val isWeb get() = kind == CardKind.WEB
    val isGroup get() = kind == CardKind.GROUP
}

data class Space(
    val id: String = newId(),
    val name: String,
    /** ARGB accent, as on desktop (`#2f66f5`). */
    val accent: Long = ACCENTS.first(),
    val private: Boolean = false,
    val cards: List<Card> = emptyList(),
) {
    /** Top-level grid cards: pinned first, then in the user's order. */
    val gridCards: List<Card> get() = cards.filter { it.groupId == null }.sortedByDescending { it.pinned }
    fun children(groupId: String): List<Card> = cards.filter { it.groupId == groupId }
    val webCards: List<Card> get() = cards.filter { it.isWeb }
}

data class Bookmark(val url: String, val title: String, val addedAt: Long, val pinned: Boolean = false)

data class HistoryEntry(val url: String, val title: String, val visitedAt: Long)

/** A download started from Starlight; [systemId] is the DownloadManager id. */
data class DownloadEntry(
    val systemId: Long,
    val title: String,
    val url: String,
    val mime: String?,
    val startedAt: Long,
)

enum class ThemeMode(val label: String) { SYSTEM("Sistema"), LIGHT("Claro"), DARK("Oscuro") }

enum class AiProvider(val label: String, val url: String) {
    CLAUDE("Claude", "https://claude.ai/new"),
    GEMINI("Gemini", "https://gemini.google.com/app"),
}

data class Settings(
    val searchEngine: String = "duckduckgo",
    val adblock: Boolean = true,
    val starfield: Boolean = true,
    val theme: ThemeMode = ThemeMode.SYSTEM,
    val aiProvider: AiProvider = AiProvider.CLAUDE,
    val desktopByDefault: Boolean = false,
)

data class AppState(
    val spaces: List<Space>,
    val activeSpaceId: String,
    val bookmarks: List<Bookmark> = emptyList(),
    val history: List<HistoryEntry> = emptyList(),
    val downloads: List<DownloadEntry> = emptyList(),
    val settings: Settings = Settings(),
) {
    val activeSpace: Space get() = spaces.firstOrNull { it.id == activeSpaceId } ?: spaces.first()

    fun findCard(cardId: String): Pair<Space, Card>? {
        for (space in spaces) {
            val card = space.cards.firstOrNull { it.id == cardId }
            if (card != null) return space to card
        }
        return null
    }

    fun isBookmarked(url: String): Boolean = bookmarks.any { it.url == url }

    companion object {
        fun firstRun(): AppState {
            val personal = Space(
                name = "Personal",
                accent = ACCENTS[0],
                cards = listOf(
                    Card(kind = CardKind.WIDGET, widget = WidgetType.CLOCK, title = "Reloj", pill = "Local", pinned = true),
                    Card(kind = CardKind.WIDGET, widget = WidgetType.WEATHER, title = "Clima", pill = "Madrid",
                        widgetData = """{"city":"Madrid","latitude":40.4168,"longitude":-3.7038,"units":"C"}"""),
                    Card(url = "https://es.wikipedia.org/", title = "Wikipedia", pill = "Saber", size = CardSize.S2x1),
                    Card(kind = CardKind.WIDGET, widget = WidgetType.TASKS, title = "Tareas del día", size = CardSize.S2x2,
                        widgetData = """{"items":[{"id":"t1","text":"Probar el grid bento","done":true},{"id":"t2","text":"Desliza hacia abajo para actualizar","done":false},{"id":"t3","text":"Mantén pulsada una tarjeta","done":false}]}"""),
                    Card(url = "https://www.youtube.com/", title = "YouTube", pill = "Vídeo"),
                    Card(kind = CardKind.WIDGET, widget = WidgetType.NOTES, title = "Notas rápidas", pill = "Borrador",
                        widgetData = """{"text":""}"""),
                ),
            )
            val work = Space(
                name = "Trabajo",
                accent = ACCENTS[1],
                cards = listOf(
                    Card(url = "https://github.com/bagpotato/Starlight", title = "GitHub · Starlight", pill = "Repo", size = CardSize.S2x2),
                    Card(kind = CardKind.WIDGET, widget = WidgetType.RSS, title = "Hacker News", pill = "RSS", size = CardSize.S2x2,
                        widgetData = """{"feed":"https://hnrss.org/frontpage","maxItems":10}"""),
                ),
            )
            return AppState(spaces = listOf(personal, work), activeSpaceId = personal.id)
        }
    }
}

/** Space accents offered in the editor; the first three match the plan's prototype. */
val ACCENTS: List<Long> = listOf(
    0xFF2F66F5, 0xFF0E9F6E, 0xFF7C4DFF, 0xFFE8590C, 0xFFD6336C, 0xFF0C8599, 0xFFB08800, 0xFF5C6B82,
)
const val PRIVATE_ACCENT: Long = 0xFF7C4DFF

fun newId(): String = UUID.randomUUID().toString()

fun accentHex(argb: Long): String = "#%06x".format(argb and 0xFFFFFF)

fun parseAccent(hex: String?): Long? {
    val h = hex?.removePrefix("#") ?: return null
    if (h.length != 6 || !h.all { it.isDigit() || it.lowercaseChar() in 'a'..'f' }) return null
    return 0xFF000000 or h.toLong(16)
}
