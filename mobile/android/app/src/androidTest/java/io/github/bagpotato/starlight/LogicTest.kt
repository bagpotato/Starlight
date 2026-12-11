package io.github.bagpotato.starlight

import android.net.Uri
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bagpotato.starlight.data.AppState
import io.github.bagpotato.starlight.data.Backup
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.CardKind
import io.github.bagpotato.starlight.data.CardSize
import io.github.bagpotato.starlight.data.Space
import io.github.bagpotato.starlight.data.WidgetType
import io.github.bagpotato.starlight.data.pack
import io.github.bagpotato.starlight.web.AdBlocker
import io.github.bagpotato.starlight.web.resolveInput
import io.github.bagpotato.starlight.widgets.WidgetRepository
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LogicTest {

    @Test
    fun packIsDenseAndOverlapFree() {
        val cards = listOf(CardSize.S1x1, CardSize.S2x2, CardSize.S1x1, CardSize.S2x1, CardSize.S1x1).map { Card(size = it) }
        val placed = pack(cards, 2)
        val cells = HashSet<Pair<Int, Int>>()
        for ((c, x, y) in placed) {
            for (dx in 0 until c.size.w) for (dy in 0 until c.size.h) assertTrue("overlap", cells.add(x + dx to y + dy))
            assertTrue(x + c.size.w <= 2)
        }
        // 1x1 at (0,0); 2x2 goes below; the next 1x1 fills (1,0).
        assertEquals(Triple(cards[2], 1, 0), placed[2])
    }

    @Test
    fun backupRoundTripsAndMatchesDesktopShape() {
        val pub = Space(
            name = "Personal",
            cards = listOf(
                Card(url = "https://example.com/", title = "Ex", size = CardSize.S2x1, pill = "Guía"),
                Card(kind = CardKind.WIDGET, widget = WidgetType.NOTES, widgetData = """{"text":"hola"}"""),
                Card(kind = CardKind.GROUP, title = "G", size = CardSize.S2x2),
            ),
        )
        val grouped = pub.copy(cards = pub.cards + Card(url = "https://child.example/", groupId = pub.cards[2].id))
        val priv = Space(name = "Secreto", private = true, cards = listOf(Card(url = "https://secret.example/")))
        val json = Backup.export(AppState(spaces = listOf(grouped, priv), activeSpaceId = grouped.id))
        val root = JSONObject(json)

        assertEquals(1, root.getInt("version"))
        assertEquals("private spaces are never exported", 1, root.getJSONArray("spaces").length())
        val layout = root.getJSONArray("layouts").getJSONObject(0)
        assertEquals("sm", layout.getString("breakpoint"))
        val first = layout.getJSONArray("items").getJSONObject(0)
        assertEquals(4, first.getInt("w")); assertEquals(2, first.getInt("h"))
        val kinds = (0 until root.getJSONArray("cards").length()).map { root.getJSONArray("cards").getJSONObject(it).getJSONObject("card").getString("kind") }
        assertEquals(listOf("web", "widget", "group", "web"), kinds)
        assertFalse(json.contains("secret.example"))

        val back = Backup.import(json)
        assertEquals(0, back.skippedCards)
        val s = back.spaces.single()
        assertEquals("Personal", s.name)
        val web = s.cards.first { it.url == "https://example.com/" }
        assertEquals(CardSize.S2x1, web.size)
        assertEquals("Guía", web.pill)
        val group = s.cards.first { it.isGroup }
        assertEquals(group.id, s.cards.first { it.url == "https://child.example/" }.groupId)
        assertEquals("hola", JSONObject(s.cards.first { it.widget == WidgetType.NOTES }.widgetData).getString("text"))
    }

    @Test
    fun importsADesktopBundleAndSkipsUnknownWidgets() {
        val desktop = """
            {"version":1,"exportedAt":0,
             "spaces":[{"id":"s1","name":"Escritorio","accent":"#0e9f6e","order":0}],
             "cards":[
               {"spaceId":"s1","card":{"kind":"web","id":"a","url":"https://github.com/"}},
               {"spaceId":"s1","card":{"kind":"web","id":"b","url":"javascript:alert(1)"}},
               {"spaceId":"s1","card":{"kind":"widget","id":"c","widgetId":"starlight.builtin.monitor","instanceSettings":{}}},
               {"spaceId":"s1","card":{"kind":"widget","id":"d","widgetId":"tasks-checklist","instanceSettings":{"items":[]}}}
             ],
             "layouts":[{"spaceId":"s1","breakpoint":"xl","items":[
               {"i":"d","x":0,"y":0,"w":6,"h":4},{"i":"a","x":6,"y":0,"w":3,"h":2}]}],
             "widgetSettings":{"d":{"items":[{"id":"1","text":"x","done":false}]}}}
        """.trimIndent()
        val r = Backup.import(desktop)
        assertEquals(2, r.skippedCards)
        val s = r.spaces.single()
        assertEquals(0xFF0E9F6E, s.accent)
        assertEquals(WidgetType.TASKS, s.cards[0].widget)
        assertEquals(CardSize.S2x2, s.cards[0].size)
        assertEquals(CardSize.S1x1, s.cards[1].size)
        assertTrue(s.cards[0].widgetData.contains("\"text\":\"x\""))
    }

    /** `desktop-export.json` is what sl-core exported after importing a mobile backup. */
    @Test
    fun importsWhatDesktopExports() {
        val ctx = InstrumentationRegistry.getInstrumentation().context
        val json = ctx.assets.open("desktop-export.json").bufferedReader().readText()
        val r = Backup.import(json)
        assertEquals(0, r.skippedCards)
        assertEquals(listOf("Personal", "Trabajo"), r.spaces.map { it.name })
        val personal = r.spaces[0]
        assertEquals(8, personal.cards.size)
        val group = personal.cards.single { it.isGroup }
        assertEquals("Lecturas", group.title)
        assertEquals(1, personal.children(group.id).size)
        assertEquals(CardSize.S2x1, personal.cards.first { it.url == "https://es.wikipedia.org/" }.size)
        assertTrue(personal.cards.any { it.widget == WidgetType.WEATHER })
    }

    @Test
    fun adblockHonoursThirdPartyAndExceptions() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val ab = AdBlocker.fromAssets(ctx)
        assertTrue(ab.shouldBlock(Uri.parse("https://securepubads.doubleclick.net/x.js"), "news.example"))
        assertFalse("first-party analytics allowed", ab.shouldBlock(Uri.parse("https://www.google-analytics.com/a.js"), "google-analytics.com"))
        assertTrue(ab.shouldBlock(Uri.parse("https://www.google-analytics.com/a.js"), "news.example"))
        assertFalse("Qwant exception", ab.shouldBlock(Uri.parse("https://dd.qwant.com/js"), "www.qwant.com"))
        assertTrue(ab.shouldBlock(Uri.parse("https://example.com/adsbygoogle.js"), "example.com"))
        assertFalse(ab.shouldBlock(Uri.parse("https://example.com/app.js"), "example.com"))
        assertTrue(ab.cosmeticCss.contains(".adsbygoogle"))
    }

    @Test
    fun parsesRssAndAtomAndDropsNonHttpLinks() {
        val rss = """<?xml version="1.0"?><rss><channel><title>Feed</title>
            <item><title>Uno</title><link>https://a.example/1</link></item>
            <item><title>Malo</title><link>javascript:alert(1)</link></item>
            </channel></rss>"""
        assertEquals(listOf("Uno"), WidgetRepository.parseFeed(rss.byteInputStream(), 10).map { it.title })
        val atom = """<feed xmlns="http://www.w3.org/2005/Atom"><title>F</title>
            <entry><title>Dos</title><link rel="alternate" href="https://b.example/2"/></entry></feed>"""
        val h = WidgetRepository.parseFeed(atom.byteInputStream(), 10).single()
        assertEquals("https://b.example/2", h.link)
    }

    @Test
    fun omniboxResolvesUrlsAndSearches() {
        assertEquals("https://example.com", resolveInput("example.com", "google"))
        assertEquals("http://localhost:8080", resolveInput("localhost:8080", "google"))
        assertTrue(resolveInput("javascript:alert(1)", "duckduckgo").startsWith("https://duckduckgo.com/?q="))
        assertTrue(resolveInput("gatos espaciales", "qwant").startsWith("https://www.qwant.com/?q=gatos+espaciales"))
    }
}
