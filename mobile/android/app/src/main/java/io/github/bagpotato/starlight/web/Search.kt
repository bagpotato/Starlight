package io.github.bagpotato.starlight.web

import android.net.Uri
import java.net.URLEncoder

data class SearchEngine(val id: String, val label: String, val template: String)

/** Same presets as the desktop omnibox (`ui/src/security/url.ts`). */
val SEARCH_ENGINES = listOf(
    SearchEngine("google", "Google", "https://www.google.com/search?q={searchTerms}"),
    SearchEngine("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q={searchTerms}"),
    SearchEngine("bing", "Bing", "https://www.bing.com/search?q={searchTerms}"),
    SearchEngine("kagi", "Kagi", "https://kagi.com/search?q={searchTerms}"),
    SearchEngine("qwant", "Qwant", "https://www.qwant.com/?q={searchTerms}"),
    SearchEngine("perplexity", "Perplexity", "https://www.perplexity.ai/search?q={searchTerms}"),
)

fun engineById(id: String): SearchEngine = SEARCH_ENGINES.firstOrNull { it.id == id } ?: SEARCH_ENGINES.first()

private val HOST_LIKE = Regex("""^([a-z0-9-]+\.)+[a-z]{2,}(:\d{1,5})?(/.*)?$""", RegexOption.IGNORE_CASE)
private val IPV4_LIKE = Regex("""^\d{1,3}(\.\d{1,3}){3}(:\d{1,5})?(/.*)?$""")
private val LOCALHOST = Regex("""^localhost(:\d{1,5})?(/.*)?$""", RegexOption.IGNORE_CASE)

/**
 * Turns omnibox input into a loadable URL. Only http(s) is navigable; anything
 * else (javascript:, file:, intent:, data:) is treated as a search query.
 */
fun resolveInput(raw: String, engineId: String): String {
    val text = raw.trim()
    if (text.isEmpty()) return "about:blank"
    val lower = text.lowercase()
    if (lower.startsWith("http://") || lower.startsWith("https://")) {
        val uri = Uri.parse(text)
        if (!uri.host.isNullOrBlank()) return text
    }
    if (!text.contains(' ')) {
        if (HOST_LIKE.matches(text)) return "https://$text"
        if (IPV4_LIKE.matches(text) || LOCALHOST.matches(text)) return "http://$text"
    }
    return searchUrl(text, engineId)
}

fun searchUrl(query: String, engineId: String): String =
    engineById(engineId).template.replace("{searchTerms}", URLEncoder.encode(query, "UTF-8"))

/** Extracts the first http(s) URL in shared text, if any. */
fun firstUrlIn(text: String): String? = Regex("""https?://\S+""").find(text)?.value

fun displayHost(url: String): String = try {
    Uri.parse(url).host?.removePrefix("www.") ?: url
} catch (_: Exception) {
    url
}
