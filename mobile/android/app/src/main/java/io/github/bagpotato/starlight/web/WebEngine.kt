package io.github.bagpotato.starlight.web

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.net.Uri
import android.os.Bundle
import android.os.Message
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.StarlightStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/** Observable per-card browsing state, read by Compose. */
class TabState(val cardId: String) {
    var url by mutableStateOf("")
    var title by mutableStateOf("")
    var progress by mutableIntStateOf(0)
    var loading by mutableStateOf(false)
    var canGoBack by mutableStateOf(false)
    var canGoForward by mutableStateOf(false)
    var blocked by mutableIntStateOf(0)
    var crashed by mutableStateOf(false)
    var favicon by mutableStateOf<ImageBitmap?>(null)
    var thumbnail by mutableStateOf<ImageBitmap?>(null)
    /** Page scrolled down: hide the tab bar and compact the URL dock. */
    var chromeCollapsed by mutableStateOf(false)
    var mediaPlaying by mutableStateOf(false)
    var mediaMuted by mutableStateOf(false)
    /** Main document that failed to load: never recorded in history. */
    var failedUrl: String? = null
}

/** A permission a page asked for, waiting for the user's answer. */
class WebPermissionAsk(
    val origin: String,
    /** Any of "camera", "microphone", "location". */
    val kinds: List<String>,
    val private: Boolean,
    val answer: (Boolean) -> Unit,
)

/** What the engine needs from the hosting activity. */
interface WebHost {
    fun showFileChooser(callback: ValueCallback<Array<Uri>>, params: WebChromeClient.FileChooserParams): Boolean
    fun showCustomView(view: View, callback: WebChromeClient.CustomViewCallback)
    fun hideCustomView()
    fun download(url: String, userAgent: String, contentDisposition: String?, mimeType: String?, private: Boolean)
    fun askPermission(ask: WebPermissionAsk)
    /** The main document of [cardId] failed to load (offline, DNS, TLS...). */
    fun loadFailed(cardId: String, description: String)
    fun toast(message: String)
}

/**
 * Owns the WebViews. On the board, web cards are snapshots; a real WebView only
 * lives for the focused card plus a small LRU cache (and for any card playing
 * audio in the background). Evicted cards keep their back/forward stack via
 * `saveState` and come back where they were.
 *
 * Private spaces get their own WebView profile (cookies, storage, cache) when
 * the device's WebView supports multi-profile, deleted when the last private
 * view closes and on every launch.
 */
@SuppressLint("SetJavaScriptEnabled")
class WebEngine(
    private val context: Context,
    private val store: StarlightStore,
    private val adBlocker: AdBlocker,
    private val scope: CoroutineScope,
    private val host: WebHost,
) {
    private val tabs = HashMap<String, TabState>()
    private val live = LinkedHashMap<String, WebView>(8, 0.75f, true)
    private val savedStates = HashMap<String, Bundle>()
    private val privateIds = HashSet<String>()
    private val pageHosts = ConcurrentHashMap<Int, String>()
    private val thumbDir = File(context.filesDir, "thumbs").apply { mkdirs() }
    private val iconDir = File(context.filesDir, "icons").apply { mkdirs() }
    private var aiView: WebView? = null
    private var aiUrl: String? = null

    /** Card currently shown full-screen; never evicted. */
    var focusedId: String? = null

    /** Requests blocked this session, across all cards. */
    var blockedTotal by mutableIntStateOf(0)
        private set

    /** Cards with audio/video playing, most recent last. */
    val playing = mutableStateListOf<String>()

    val aiTab = TabState(AI_ID)

    val privateIsolation: Boolean = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)

    init {
        wipePrivateProfile()
    }

    fun tab(cardId: String): TabState = tabs.getOrPut(cardId) {
        TabState(cardId).also { loadImages(it) }
    }

    fun peek(cardId: String): WebView? = if (cardId == AI_ID) aiView else live[cardId]

    fun isLive(cardId: String) = cardId in live

    /** Returns the live view for [card], creating (and restoring or loading) it if needed. */
    fun obtain(card: Card, private: Boolean): WebView {
        live[card.id]?.let { return it }
        val tab = tab(card.id)
        tab.crashed = false
        val view = create(card, private, tab, ai = false)
        live[card.id] = view
        if (timersPaused) { view.resumeTimers(); timersPaused = false }
        val saved = savedStates.remove(card.id)
        if (saved == null || view.restoreState(saved) == null) view.loadUrl(card.url)
        trimPool()
        return view
    }

    /** The docked assistant page (Claude or Gemini): one view, never in the card pool. */
    fun obtainAi(url: String): WebView {
        val existing = aiView
        if (existing != null) {
            if (aiUrl != url) { existing.loadUrl(url); aiUrl = url }
            return existing
        }
        val view = create(Card(id = AI_ID, url = url), private = false, tab = aiTab, ai = true)
        aiView = view
        aiUrl = url
        view.loadUrl(url)
        return view
    }

    fun load(cardId: String, url: String) {
        peek(cardId)?.loadUrl(url)
    }

    fun setDesktopMode(cardId: String, enabled: Boolean) {
        val view = live[cardId] ?: return
        applyUserAgent(view, enabled)
        view.reload()
    }

    fun setMuted(cardId: String, muted: Boolean) {
        live[cardId]?.evaluateJavascript("document.querySelectorAll('audio,video').forEach(function(m){m.muted=$muted});", null)
        tab(cardId).mediaMuted = muted
    }

    fun stopMedia(cardId: String) {
        live[cardId]?.evaluateJavascript("document.querySelectorAll('audio,video').forEach(function(m){m.pause()});", null)
        tab(cardId).mediaPlaying = false
        playing.remove(cardId)
    }

    /** Draws the visible page into a half-size bitmap for the board tile. */
    fun capture(cardId: String) {
        val view = live[cardId] ?: return
        if (view.width <= 0 || view.height <= 0) return
        val bitmap = try {
            val scale = 0.5f
            createBitmap((view.width * scale).toInt(), (view.height * scale).toInt()).also { bmp ->
                val canvas = Canvas(bmp)
                canvas.scale(scale, scale)
                canvas.translate(-view.scrollX.toFloat(), -view.scrollY.toFloat())
                view.draw(canvas)
            }
        } catch (e: Throwable) {
            Log.w(TAG, "Snapshot failed", e)
            return
        }
        tab(cardId).thumbnail = bitmap.asImageBitmap()
        if (cardId in privateIds) return
        scope.launch(Dispatchers.IO) {
            runCatching {
                File(thumbDir, "$cardId.webp").outputStream().use {
                    @Suppress("DEPRECATION")
                    bitmap.compress(Bitmap.CompressFormat.WEBP, 70, it)
                }
            }
        }
    }

    /** Pull-to-refresh on the board: re-snapshot the cards still alive. */
    fun refreshPreviews() = live.keys.toList().forEach(::capture)

    /** Destroys the card's view and forgets its browsing state (thumbnail kept for undo). */
    fun close(cardId: String) {
        live.remove(cardId)?.let(::destroy)
        savedStates.remove(cardId)
        playing.remove(cardId)
        tabs[cardId]?.apply { mediaPlaying = false; loading = false }
        val wasPrivate = privateIds.remove(cardId)
        if (wasPrivate && privateIds.isEmpty()) wipePrivateProfile()
    }

    /** Deletes the stored thumbnail and favicon once a removal can no longer be undone. */
    fun forget(cardId: String) {
        tabs.remove(cardId)
        scope.launch(Dispatchers.IO) {
            File(thumbDir, "$cardId.webp").delete()
            File(iconDir, "$cardId.png").delete()
        }
    }

    /** `pauseTimers` is process-wide, so remember it to undo it on whichever view exists next. */
    private var timersPaused = false

    fun onPause() {
        (live.values + listOfNotNull(aiView)).forEach { it.onPause() }
        (live.values.firstOrNull() ?: aiView)?.let { it.pauseTimers(); timersPaused = true }
        CookieManager.getInstance().flush()
    }

    fun onResume() {
        (live.values.firstOrNull() ?: aiView)?.let { it.resumeTimers(); timersPaused = false }
        (live.values + listOfNotNull(aiView)).forEach { it.onResume() }
    }

    fun clearBrowsingData() {
        CookieManager.getInstance().removeAllCookies(null)
        android.webkit.WebStorage.getInstance().deleteAllData()
        (live.values + listOfNotNull(aiView)).forEach { it.clearCache(true); it.clearHistory() }
        savedStates.clear()
    }

    fun destroyAll() {
        live.values.toList().forEach(::destroy)
        live.clear()
        aiView?.let(::destroy)
        aiView = null
        playing.clear()
        privateIds.clear()
        wipePrivateProfile()
    }

    // --- Internals ----------------------------------------------------------

    private fun trimPool() {
        while (live.size > MAX_LIVE) {
            val victim = live.keys.firstOrNull { it != focusedId && it !in playing } ?: return
            val view = live.remove(victim) ?: return
            if (victim !in privateIds) savedStates[victim] = Bundle().also { view.saveState(it) }
            destroy(view)
        }
    }

    private fun destroy(view: WebView) {
        pageHosts.remove(System.identityHashCode(view))
        (view.parent as? ViewGroup)?.removeView(view)
        view.stopLoading()
        view.webChromeClient = null
        view.destroy()
    }

    private fun wipePrivateProfile() {
        if (!privateIsolation) return
        try {
            val profiles = ProfileStore.getInstance()
            if (PRIVATE_PROFILE in profiles.allProfileNames) profiles.deleteProfile(PRIVATE_PROFILE)
        } catch (e: Exception) {
            Log.w(TAG, "Private profile still in use; it will be wiped on next launch", e)
        }
    }

    /** Reports play/pause/mute of any media element on the page to [MediaBridge]. */
    private val mediaScript = """
        (function(){if(window.__slMedia)return;window.__slMedia=1;
        function s(){var p=false,m=true,any=false;document.querySelectorAll('audio,video').forEach(function(e){
          if(!e.paused&&!e.ended){p=true;any=true;if(!e.muted&&e.volume>0)m=false;}});
          try{StarlightMedia.state(p,any?m:false);}catch(_){}}
        ['play','playing','pause','ended','volumechange','emptied'].forEach(function(t){document.addEventListener(t,s,true);});})();
    """.trimIndent()

    private inner class MediaBridge(private val cardId: String, private val view: WebView) {
        @JavascriptInterface
        fun state(isPlaying: Boolean, isMuted: Boolean) {
            view.post {
                val tab = tab(cardId)
                tab.mediaPlaying = isPlaying
                tab.mediaMuted = isMuted
                playing.remove(cardId)
                if (isPlaying) playing.add(cardId)
            }
        }
    }

    private fun create(card: Card, private: Boolean, tab: TabState, ai: Boolean): WebView {
        val view = WebView(context)
        if (private) {
            privateIds += card.id
            if (privateIsolation) {
                ProfileStore.getInstance().getOrCreateProfile(PRIVATE_PROFILE)
                WebViewCompat.setProfile(view, PRIVATE_PROFILE)
            }
        }
        view.layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = true
            loadWithOverviewMode = true
            useWideViewPort = true
            builtInZoomControls = true
            displayZoomControls = false
            setSupportMultipleWindows(false)
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            if (private) cacheMode = WebSettings.LOAD_NO_CACHE
        }
        defaultUserAgent = defaultUserAgent ?: view.settings.userAgentString
        applyUserAgent(view, card.desktopMode)
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, ai)
        if (!ai) view.addJavascriptInterface(MediaBridge(card.id, view), "StarlightMedia")

        var lastY = 0
        view.setOnScrollChangeListener { _, _, y, _, _ ->
            val dy = y - lastY
            lastY = y
            when {
                y < 24 -> tab.chromeCollapsed = false
                dy > 14 -> tab.chromeCollapsed = true
                dy < -14 -> tab.chromeCollapsed = false
            }
        }

        val viewKey = System.identityHashCode(view)
        view.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(v: WebView, request: WebResourceRequest): Boolean {
                val uri = request.url
                return when (uri.scheme?.lowercase()) {
                    "http", "https", "about", "data", "blob" -> false
                    else -> {
                        openExternally(uri, v); true
                    }
                }
            }

            override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) {
                tab.loading = true
                if (url != tab.failedUrl) tab.failedUrl = null
                tab.url = url
                tab.blocked = 0
                tab.chromeCollapsed = false
                Uri.parse(url).host?.let { pageHosts[viewKey] = it.lowercase() }
            }

            override fun onPageCommitVisible(v: WebView, url: String) {
                injectCosmetics(v)
                if (!ai) v.evaluateJavascript(mediaScript, null)
            }

            override fun onPageFinished(v: WebView, url: String) {
                tab.loading = false
                injectCosmetics(v)
                if (!ai) v.evaluateJavascript(mediaScript, null)
                syncNav(v, tab)
            }

            override fun doUpdateVisitedHistory(v: WebView, url: String, isReload: Boolean) {
                tab.url = url
                Uri.parse(url).host?.let { pageHosts[viewKey] = it.lowercase() }
                syncNav(v, tab)
                if (!ai && url.startsWith("http")) {
                    store.updateCardPage(card.id, url, v.title.orEmpty())
                    if (!private && !isReload && url != tab.failedUrl) store.recordVisit(url, v.title.orEmpty())
                }
            }

            override fun onReceivedError(v: WebView, request: WebResourceRequest, error: android.webkit.WebResourceError) {
                if (request.isForMainFrame) {
                    tab.loading = false
                    tab.failedUrl = request.url.toString()
                    if (!ai) store.dropFailedVisit(request.url.toString())
                    host.loadFailed(card.id, error.description?.toString().orEmpty())
                }
            }

            override fun shouldInterceptRequest(v: WebView, request: WebResourceRequest): WebResourceResponse? {
                if (request.isForMainFrame || !store.current.settings.adblock) return null
                if (!adBlocker.shouldBlock(request.url, pageHosts[viewKey])) return null
                v.post { tab.blocked++; blockedTotal++ }
                return WebResourceResponse("text/plain", "utf-8", 204, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))
            }

            override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                Log.w(TAG, "Renderer gone for ${card.id} (crash=${detail.didCrash()})")
                if (ai) aiView = null else if (live[card.id] === v) live.remove(card.id)
                playing.remove(card.id)
                destroy(v)
                tab.crashed = true
                tab.loading = false
                return true
            }
        }

        view.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(v: WebView, newProgress: Int) {
                tab.progress = newProgress
            }

            override fun onReceivedTitle(v: WebView, title: String?) {
                val t = title.orEmpty()
                tab.title = t
                val url = v.url ?: return
                if (!ai && url.startsWith("http")) {
                    store.updateCardPage(card.id, url, t)
                    if (!private && url != tab.failedUrl) store.recordVisit(url, t)
                }
            }

            override fun onReceivedIcon(v: WebView, icon: Bitmap?) {
                icon ?: return
                tab.favicon = icon.asImageBitmap()
                if (private || ai) return
                val copy = icon.scale(64, 64)
                scope.launch(Dispatchers.IO) {
                    runCatching { File(iconDir, "${card.id}.png").outputStream().use { copy.compress(Bitmap.CompressFormat.PNG, 100, it) } }
                }
            }

            override fun onShowFileChooser(v: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean =
                host.showFileChooser(callback, params)

            override fun onShowCustomView(view: View, callback: CustomViewCallback) = host.showCustomView(view, callback)

            override fun onHideCustomView() = host.hideCustomView()

            override fun onPermissionRequest(request: PermissionRequest) {
                val kinds = request.resources.mapNotNull {
                    when (it) {
                        PermissionRequest.RESOURCE_VIDEO_CAPTURE -> "camera"
                        PermissionRequest.RESOURCE_AUDIO_CAPTURE -> "microphone"
                        else -> null
                    }
                }
                if (kinds.isEmpty()) { request.deny(); return }
                val origin = request.origin.host ?: request.origin.toString()
                host.askPermission(WebPermissionAsk(origin, kinds, private) { granted ->
                    if (granted) request.grant(request.resources.filter {
                        it == PermissionRequest.RESOURCE_VIDEO_CAPTURE || it == PermissionRequest.RESOURCE_AUDIO_CAPTURE
                    }.toTypedArray()) else request.deny()
                })
            }

            override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) {
                val name = Uri.parse(origin).host ?: origin
                // Never remember the grant: private spaces must not keep it, and a one-off answer is clearer.
                host.askPermission(WebPermissionAsk(name, listOf("location"), private) { granted -> callback.invoke(origin, granted, false) })
            }

            override fun onCreateWindow(v: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message?) = false
        }

        view.setDownloadListener { url, userAgent, contentDisposition, mimeType, _ ->
            host.download(url, userAgent, contentDisposition, mimeType, private)
        }
        return view
    }

    private fun syncNav(v: WebView, tab: TabState) {
        tab.canGoBack = v.canGoBack()
        tab.canGoForward = v.canGoForward()
    }

    private fun injectCosmetics(v: WebView) {
        val css = adBlocker.cosmeticCss
        if (css.isEmpty() || !store.current.settings.adblock) return
        val js = """
            (function(){if(document.getElementById('sl-cosmetic'))return;
            var s=document.createElement('style');s.id='sl-cosmetic';
            s.textContent=${JSONObject.quote(css)};
            (document.head||document.documentElement).appendChild(s);})();
        """.trimIndent()
        v.evaluateJavascript(js, null)
    }

    private fun applyUserAgent(view: WebView, desktop: Boolean) {
        val base = defaultUserAgent ?: return
        view.settings.userAgentString = if (desktop) desktopUserAgent(base) else null
    }

    private fun openExternally(uri: Uri, v: WebView) {
        try {
            val intent = if (uri.scheme == "intent") {
                Intent.parseUri(uri.toString(), Intent.URI_INTENT_SCHEME).apply {
                    addCategory(Intent.CATEGORY_BROWSABLE)
                    component = null
                    selector = null
                }
            } else {
                Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
            }
            try {
                context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            } catch (e: ActivityNotFoundException) {
                val fallback = intent.getStringExtra("browser_fallback_url")
                if (fallback != null && fallback.startsWith("http")) v.loadUrl(fallback)
                else host.toast("No hay ninguna app para abrir este enlace")
            }
        } catch (e: Exception) {
            Log.w(TAG, "Bad external link $uri", e)
        }
    }

    private fun loadImages(tab: TabState) {
        val id = tab.cardId
        scope.launch {
            val (thumb, icon) = withContext(Dispatchers.IO) {
                val t = File(thumbDir, "$id.webp").takeIf { it.exists() }?.let { BitmapFactory.decodeFile(it.path) }
                val i = File(iconDir, "$id.png").takeIf { it.exists() }?.let { BitmapFactory.decodeFile(it.path) }
                t to i
            }
            if (tab.thumbnail == null) thumb?.let { tab.thumbnail = it.asImageBitmap() }
            if (tab.favicon == null) icon?.let { tab.favicon = it.asImageBitmap() }
        }
    }

    companion object {
        private const val TAG = "StarlightWeb"
        /** Focused card + a cache of 2, per the mobile plan. */
        private const val MAX_LIVE = 3
        const val PRIVATE_PROFILE = "starlight-private"
        const val AI_ID = "sl-ai-panel"
        private var defaultUserAgent: String? = null

        fun desktopUserAgent(mobile: String): String = mobile
            .replace(Regex("""\(Linux; Android[^)]*\)"""), "(X11; Linux x86_64)")
            .replace(" Mobile", "")
            .replace("Version/4.0 ", "")
            .replace("; wv", "")
    }
}
