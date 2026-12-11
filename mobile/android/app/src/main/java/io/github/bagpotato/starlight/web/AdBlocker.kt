package io.github.bagpotato.starlight.web

import android.content.Context
import android.net.Uri

/**
 * Small subset of the Adblock Plus syntax, enough for Starlight's built-in list
 * (`crates/sl-adblock/src/fallback.txt`, copied into assets at build time):
 *
 *  - `||host^` and `||host/path^` network rules, with `$third-party`
 *  - `@@||host^$domain=a.com|b.com` exceptions
 *  - `/path/fragment` substring rules (a trailing wildcard is dropped) (other options ignored)
 *  - `##selector` generic cosmetic rules
 */
class AdBlocker private constructor(
    private val hostRules: Map<String, Rule>,
    private val hostPathRules: List<Pair<String, String>>,
    private val pathRules: List<String>,
    private val exceptions: Map<String, Set<String>>,
    cosmetic: List<String>,
) {
    data class Rule(val thirdPartyOnly: Boolean)

    /** CSS injected after each page commit to hide common ad slots. */
    val cosmeticCss: String = if (cosmetic.isEmpty()) "" else cosmetic.joinToString(",") + "{display:none!important}"

    fun shouldBlock(url: Uri, pageHost: String?): Boolean {
        val host = url.host?.lowercase() ?: return false
        val scheme = url.scheme ?: return false
        if (scheme != "http" && scheme != "https") return false
        if (isException(host, pageHost)) return false

        val thirdParty = pageHost == null || !sameSite(host, pageHost)
        var h = host
        while (true) {
            hostRules[h]?.let { rule -> if (!rule.thirdPartyOnly || thirdParty) return true }
            val dot = h.indexOf('.')
            if (dot < 0) break
            h = h.substring(dot + 1)
        }
        val path = url.encodedPath ?: ""
        for ((rh, rp) in hostPathRules) {
            if ((host == rh || host.endsWith(".$rh")) && path.startsWith(rp)) return true
        }
        return pathRules.any { path.contains(it) }
    }

    private fun isException(host: String, pageHost: String?): Boolean {
        for ((exHost, domains) in exceptions) {
            if (host == exHost || host.endsWith(".$exHost")) {
                if (domains.isEmpty()) return true
                if (pageHost != null && domains.any { pageHost == it || pageHost.endsWith(".$it") }) return true
            }
        }
        return false
    }

    private fun sameSite(a: String, b: String): Boolean = registrable(a) == registrable(b)

    /** Rough eTLD+1: good enough for the third-party flag without a PSL. */
    private fun registrable(host: String): String {
        val parts = host.lowercase().removePrefix("www.").split('.')
        if (parts.size <= 2) return parts.joinToString(".")
        val tail2 = parts.takeLast(2)
        val shortSld = tail2[0].length <= 3 && tail2[1].length == 2 // co.uk, com.ar, ...
        return parts.takeLast(if (shortSld) 3 else 2).joinToString(".")
    }

    companion object {
        fun fromAssets(context: Context, name: String = "adblock.txt"): AdBlocker =
            parse(context.assets.open(name).bufferedReader().readLines())

        fun parse(lines: List<String>): AdBlocker {
            val hosts = HashMap<String, Rule>()
            val hostPaths = ArrayList<Pair<String, String>>()
            val paths = ArrayList<String>()
            val exceptions = HashMap<String, Set<String>>()
            val cosmetic = ArrayList<String>()

            for (raw in lines) {
                val line = raw.trim()
                if (line.isEmpty() || line.startsWith("!") || line.startsWith("[")) continue
                if (line.startsWith("##")) { cosmetic += line.removePrefix("##"); continue }
                if (line.contains("##") || line.contains("#@#")) continue

                val isException = line.startsWith("@@")
                val body = line.removePrefix("@@")
                val (pattern, options) = body.split('$', limit = 2).let { it[0] to it.getOrElse(1) { "" } }
                val opts = options.split(',').filter { it.isNotBlank() }

                if (pattern.startsWith("||")) {
                    val target = pattern.removePrefix("||").trimEnd('^', '*')
                    val slash = target.indexOf('/')
                    val host = (if (slash >= 0) target.substring(0, slash) else target).trimEnd('^').lowercase()
                    if (host.isEmpty()) continue
                    if (isException) {
                        val domains = opts.firstOrNull { it.startsWith("domain=") }
                            ?.removePrefix("domain=")?.split('|')?.filterNot { it.startsWith("~") }?.toSet() ?: emptySet()
                        exceptions[host] = domains
                    } else if (slash >= 0) {
                        hostPaths += host to target.substring(slash).trimEnd('^')
                    } else {
                        hosts[host] = Rule(thirdPartyOnly = "third-party" in opts)
                    }
                } else if (!isException && pattern.startsWith("/") && pattern.length > 3) {
                    paths += pattern.trimEnd('*')
                }
            }
            return AdBlocker(hosts, hostPaths, paths, exceptions, cosmetic)
        }
    }
}
