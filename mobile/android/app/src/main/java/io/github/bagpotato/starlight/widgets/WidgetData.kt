package io.github.bagpotato.starlight.widgets

import android.util.Xml
import androidx.compose.runtime.mutableStateMapOf
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.WidgetType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.xmlpull.v1.XmlPullParser
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

data class Weather(
    val temperature: Double,
    val windKmh: Double,
    val code: Int,
    val days: List<Day>,
    val fetchedAt: Long,
) {
    data class Day(val date: String, val min: Double, val max: Double, val code: Int)
}

data class Headline(val title: String, val link: String)

sealed interface Remote<out T> {
    data object Loading : Remote<Nothing>
    data class Ready<T>(val value: T, val at: Long) : Remote<T>
    data class Failed(val message: String) : Remote<Nothing>
}

/** RSS feeds offered (same list as the desktop example widget's manifest). */
val RSS_FEEDS = listOf(
    "https://hnrss.org/frontpage" to "Hacker News",
    "https://feeds.bbci.co.uk/mundo/rss.xml" to "BBC Mundo",
    "https://www.xataka.com/feedburner.xml" to "Xataka",
)

/**
 * Network data for live widgets (weather, RSS), cached in memory and refreshed
 * at most every [WEATHER_TTL] / [RSS_TTL] unless forced by pull-to-refresh.
 */
class WidgetRepository(private val scope: CoroutineScope) {
    val weather = mutableStateMapOf<String, Remote<Weather>>()
    val feeds = mutableStateMapOf<String, Remote<List<Headline>>>()

    fun ensure(card: Card, force: Boolean = false) {
        val data = runCatching { JSONObject(card.widgetData) }.getOrDefault(JSONObject())
        when (card.widget) {
            WidgetType.WEATHER -> {
                val lat = data.optDouble("latitude", 40.4168).coerceIn(-90.0, 90.0)
                val lon = data.optDouble("longitude", -3.7038).coerceIn(-180.0, 180.0)
                val f = data.optString("units") == "F"
                val key = "%.4f,%.4f,%s".format(java.util.Locale.ROOT, lat, lon, if (f) "F" else "C")
                val cur = weather[key]
                if (!force && (cur is Remote.Loading || (cur is Remote.Ready && System.currentTimeMillis() - cur.at < WEATHER_TTL))) return
                if (cur !is Remote.Ready) weather[key] = Remote.Loading
                scope.launch {
                    weather[key] = runCatching { Remote.Ready(fetchWeather(lat, lon, f), System.currentTimeMillis()) }
                        .getOrElse { if (cur is Remote.Ready) cur else Remote.Failed("Sin conexión") }
                }
            }
            WidgetType.RSS -> {
                val feed = data.optString("feed", RSS_FEEDS.first().first)
                val max = data.optInt("maxItems", 10).coerceIn(3, 30)
                val cur = feeds[feed]
                if (!force && (cur is Remote.Loading || (cur is Remote.Ready && System.currentTimeMillis() - cur.at < RSS_TTL))) return
                if (cur !is Remote.Ready) feeds[feed] = Remote.Loading
                scope.launch {
                    feeds[feed] = runCatching { Remote.Ready(fetchFeed(feed, max), System.currentTimeMillis()) }
                        .getOrElse { if (cur is Remote.Ready) cur else Remote.Failed("No se pudo leer la fuente") }
                }
            }
            else -> Unit
        }
    }

    fun weatherFor(card: Card): Remote<Weather>? {
        val data = runCatching { JSONObject(card.widgetData) }.getOrDefault(JSONObject())
        val lat = data.optDouble("latitude", 40.4168).coerceIn(-90.0, 90.0)
        val lon = data.optDouble("longitude", -3.7038).coerceIn(-180.0, 180.0)
        val f = data.optString("units") == "F"
        return weather["%.4f,%.4f,%s".format(java.util.Locale.ROOT, lat, lon, if (f) "F" else "C")]
    }

    fun feedFor(card: Card): Remote<List<Headline>>? =
        feeds[runCatching { JSONObject(card.widgetData).optString("feed", RSS_FEEDS.first().first) }.getOrDefault(RSS_FEEDS.first().first)]

    /** Open-Meteo geocoding: city name → (name, lat, lon). */
    suspend fun geocode(city: String): Triple<String, Double, Double>? = withContext(Dispatchers.IO) {
        val url = "https://geocoding-api.open-meteo.com/v1/search?count=1&language=es&format=json&name=" +
            URLEncoder.encode(city.trim().take(64), "UTF-8")
        val json = JSONObject(get(url).bufferedReader().use { it.readText() })
        val r = json.optJSONArray("results")?.optJSONObject(0) ?: return@withContext null
        Triple(r.optString("name", city), r.getDouble("latitude"), r.getDouble("longitude"))
    }

    private suspend fun fetchWeather(lat: Double, lon: Double, fahrenheit: Boolean): Weather = withContext(Dispatchers.IO) {
        val url = buildString {
            append("https://api.open-meteo.com/v1/forecast?latitude=%.4f&longitude=%.4f".format(java.util.Locale.ROOT, lat, lon))
            append("&current=temperature_2m,weather_code,wind_speed_10m")
            append("&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4")
            if (fahrenheit) append("&temperature_unit=fahrenheit")
        }
        val j = JSONObject(get(url).bufferedReader().use { it.readText() })
        val c = j.getJSONObject("current")
        val d = j.optJSONObject("daily") ?: JSONObject()
        val time = d.optJSONArray("time")
        val days = (1 until (time?.length() ?: 0).coerceAtMost(4)).map { i ->
            Weather.Day(
                time!!.getString(i),
                d.getJSONArray("temperature_2m_min").getDouble(i),
                d.getJSONArray("temperature_2m_max").getDouble(i),
                d.getJSONArray("weather_code").getInt(i),
            )
        }
        Weather(c.getDouble("temperature_2m"), c.optDouble("wind_speed_10m", 0.0), c.optInt("weather_code"), days, System.currentTimeMillis())
    }

    private suspend fun fetchFeed(url: String, max: Int): List<Headline> = withContext(Dispatchers.IO) {
        get(url).use { parseFeed(it, max) }
    }

    private fun get(url: String): InputStream {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.connectTimeout = 8000
        conn.readTimeout = 10000
        conn.setRequestProperty("User-Agent", "Starlight-Android")
        if (conn.responseCode !in 200..299) throw IllegalStateException("HTTP ${conn.responseCode}")
        return conn.inputStream
    }

    companion object {
        const val WEATHER_TTL = 15 * 60_000L
        const val RSS_TTL = 10 * 60_000L

        /** RSS 2.0 `<item>` and Atom `<entry>`; only http(s) links are kept. */
        fun parseFeed(input: InputStream, max: Int): List<Headline> {
            val p = Xml.newPullParser()
            p.setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, false)
            p.setInput(input, null)
            val out = ArrayList<Headline>()
            var inItem = false
            var title = ""
            var link = ""
            while (p.next() != XmlPullParser.END_DOCUMENT && out.size < max) {
                when (p.eventType) {
                    XmlPullParser.START_TAG -> when (p.name) {
                        "item", "entry" -> { inItem = true; title = ""; link = "" }
                        "title" -> if (inItem) title = p.nextText().trim()
                        "link" -> if (inItem) {
                            val href = p.getAttributeValue(null, "href")
                            if (href != null) { if (link.isEmpty() || p.getAttributeValue(null, "rel") == "alternate") link = href }
                            else link = p.nextText().trim()
                        }
                    }
                    XmlPullParser.END_TAG -> if (p.name == "item" || p.name == "entry") {
                        inItem = false
                        if (title.isNotEmpty() && (link.startsWith("https://") || link.startsWith("http://"))) out += Headline(title, link)
                    }
                }
            }
            return out
        }
    }
}

/** WMO weather code → (Spanish description, emoji). */
fun weatherLabel(code: Int): Pair<String, String> = when (code) {
    0 -> "Despejado" to "☀️"
    1 -> "Casi despejado" to "🌤️"
    2 -> "Parcialmente nublado" to "⛅"
    3 -> "Nublado" to "☁️"
    45, 48 -> "Niebla" to "🌫️"
    51, 53, 55, 56, 57 -> "Llovizna" to "🌦️"
    61, 63, 65, 66, 67, 80, 81, 82 -> "Lluvia" to "🌧️"
    71, 73, 75, 77, 85, 86 -> "Nieve" to "❄️"
    95, 96, 99 -> "Tormenta" to "⛈️"
    else -> "—" to "🌡️"
}
