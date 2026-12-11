package io.github.bagpotato.starlight

import android.Manifest
import android.app.DownloadManager
import android.app.SearchManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import androidx.webkit.ProfileStore
import io.github.bagpotato.starlight.data.Backup
import io.github.bagpotato.starlight.data.DownloadEntry
import io.github.bagpotato.starlight.ui.StarlightApp
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.WebHost
import io.github.bagpotato.starlight.web.WebPermissionAsk
import io.github.bagpotato.starlight.web.firstUrlIn
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** UI-facing actions that need the activity. */
interface AppActions {
    /** Leaves HTML5 fullscreen video if it is showing; returns whether it was. */
    fun exitFullscreen(): Boolean
    fun share(url: String, title: String)
    fun shareFile(uri: Uri, mime: String?)
    fun openFile(uri: Uri, mime: String?)
    fun copy(url: String)
    fun openInOtherApp(url: String)
    fun exportBackup()
    fun importBackup()
    fun setLightSystemBars(light: Boolean)
    /** Asks Android for the runtime permissions behind a web permission ("camera", "microphone", "location"). */
    fun requestAndroidPermissions(kinds: List<String>, result: (Boolean) -> Unit)
    fun toast(message: String)
}

class MainActivity : ComponentActivity(), WebHost, AppActions {

    private val vm: StarlightViewModel by viewModels()
    private lateinit var engine: WebEngine

    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private val fileLauncher = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        fileCallback?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result.resultCode, result.data))
        fileCallback = null
    }

    private var permissionResult: ((Boolean) -> Unit)? = null
    private val permissionLauncher = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        permissionResult?.invoke(granted.values.all { it })
        permissionResult = null
    }

    private val exportLauncher = registerForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        uri ?: return@registerForActivityResult
        lifecycleScope.launch {
            val ok = withContext(Dispatchers.IO) {
                runCatching {
                    contentResolver.openOutputStream(uri, "wt")!!.use { it.write(Backup.export(vm.store.current).toByteArray()) }
                }.isSuccess
            }
            vm.snackbars.show(if (ok) "Copia exportada" else "No se pudo guardar la copia")
        }
    }

    private val importLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@registerForActivityResult
        lifecycleScope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val bytes = contentResolver.openInputStream(uri)!!.use { it.readNBytesCompat(Backup.MAX_BYTES + 1) }
                    require(bytes.size <= Backup.MAX_BYTES) { "El archivo es demasiado grande" }
                    Backup.import(String(bytes, Charsets.UTF_8))
                }
            }
            result.onSuccess { r ->
                vm.store.importSpaces(r.spaces)
                val extra = if (r.skippedCards > 0) " (${r.skippedCards} tarjetas no compatibles omitidas)" else ""
                vm.snackbars.show("Importados ${r.spaces.size} espacios$extra")
            }.onFailure { vm.snackbars.show("No se pudo importar: ${it.message}") }
        }
    }

    private var customView: View? = null
    private var customCallback: WebChromeClient.CustomViewCallback? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.auto(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.auto(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        engine = WebEngine(this, vm.store, vm.adBlocker, lifecycleScope, this)
        vm.engine = engine
        if (savedInstanceState == null) handleIntent(intent)
        setContent { StarlightApp(vm = vm, engine = engine, actions = this) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    override fun onPause() {
        super.onPause()
        engine.onPause()
    }

    override fun onResume() {
        super.onResume()
        engine.onResume()
        vm.pollDownloads()
    }

    override fun onDestroy() {
        hideCustomView()
        engine.destroyAll()
        if (vm.engine === engine) vm.engine = null
        super.onDestroy()
    }

    private fun handleIntent(intent: Intent?) {
        intent ?: return
        when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString?.takeIf { it.startsWith("http") }?.let { vm.openUrl(it) }
            Intent.ACTION_WEB_SEARCH -> intent.getStringExtra(SearchManager.QUERY)?.let(vm::openInput)
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)?.let { text ->
                firstUrlIn(text)?.let { vm.openUrl(it) } ?: vm.openInput(text)
            }
        }
    }

    // --- WebHost ------------------------------------------------------------

    override fun showFileChooser(callback: ValueCallback<Array<Uri>>, params: WebChromeClient.FileChooserParams): Boolean {
        fileCallback?.onReceiveValue(null)
        fileCallback = callback
        return try {
            fileLauncher.launch(params.createIntent())
            true
        } catch (_: ActivityNotFoundException) {
            fileCallback = null
            false
        }
    }

    override fun showCustomView(view: View, callback: WebChromeClient.CustomViewCallback) {
        if (customView != null) {
            callback.onCustomViewHidden(); return
        }
        customView = view
        customCallback = callback
        view.setBackgroundColor(android.graphics.Color.BLACK)
        (window.decorView as FrameLayout).addView(
            view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    override fun hideCustomView() {
        val view = customView ?: return
        (window.decorView as FrameLayout).removeView(view)
        WindowCompat.getInsetsController(window, window.decorView).show(WindowInsetsCompat.Type.systemBars())
        customView = null
        customCallback?.onCustomViewHidden()
        customCallback = null
    }

    override fun download(url: String, userAgent: String, contentDisposition: String?, mimeType: String?, private: Boolean) {
        if (!url.startsWith("http")) {
            vm.snackbars.show("Esta descarga no es compatible"); return
        }
        val name = URLUtil.guessFileName(url, contentDisposition, mimeType)
        val cookies = if (private && engine.privateIsolation) {
            runCatching { ProfileStore.getInstance().getProfile(WebEngine.PRIVATE_PROFILE)?.cookieManager?.getCookie(url) }.getOrNull()
        } else {
            CookieManager.getInstance().getCookie(url)
        }
        val request = DownloadManager.Request(Uri.parse(url)).apply {
            setMimeType(mimeType)
            addRequestHeader("User-Agent", userAgent)
            cookies?.let { addRequestHeader("Cookie", it) }
            setTitle(name)
            setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
            } else {
                setDestinationInExternalFilesDir(this@MainActivity, Environment.DIRECTORY_DOWNLOADS, name)
            }
        }
        try {
            val id = getSystemService(DownloadManager::class.java).enqueue(request)
            // Private downloads still land in Descargas (the file is the user's), but are not listed.
            if (private) vm.snackbars.show("Descargando $name") else vm.downloadStarted(DownloadEntry(id, name, url, mimeType, System.currentTimeMillis()))
        } catch (e: Exception) {
            vm.snackbars.show("No se pudo descargar: ${e.message}")
        }
    }

    override fun loadFailed(cardId: String, description: String) {
        val why = when {
            "INTERNET_DISCONNECTED" in description -> "Sin conexión"
            "NAME_NOT_RESOLVED" in description -> "No se encuentra el sitio"
            else -> "No se pudo cargar la página"
        }
        vm.snackbars.show(why, "Reintentar") { engine.peek(cardId)?.reload() }
    }

    override fun askPermission(ask: WebPermissionAsk) {
        vm.permissionAsk?.answer?.invoke(false)
        vm.permissionAsk = ask
    }

    // --- AppActions ---------------------------------------------------------

    override fun exitFullscreen(): Boolean {
        if (customView == null) return false
        hideCustomView()
        return true
    }

    override fun share(url: String, title: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain")
            .putExtra(Intent.EXTRA_TEXT, url)
            .putExtra(Intent.EXTRA_SUBJECT, title)
        startActivity(Intent.createChooser(send, null))
    }

    override fun shareFile(uri: Uri, mime: String?) {
        val send = Intent(Intent.ACTION_SEND).setType(mime ?: "*/*").putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(Intent.createChooser(send, null))
    }

    override fun openFile(uri: Uri, mime: String?) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime ?: contentResolver.getType(uri)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        } catch (_: ActivityNotFoundException) {
            vm.snackbars.show("No hay ninguna app para abrir este archivo")
        }
    }

    override fun copy(url: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("URL", url))
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) vm.snackbars.show("Enlace copiado")
    }

    override fun openInOtherApp(url: String) {
        try {
            startActivity(Intent.createChooser(Intent(Intent.ACTION_VIEW, Uri.parse(url)), null))
        } catch (_: ActivityNotFoundException) {
            vm.snackbars.show("No hay ninguna app para abrir este enlace")
        }
    }

    override fun exportBackup() {
        val stamp = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).format(Date())
        exportLauncher.launch("starlight-backup-$stamp.json")
    }

    override fun importBackup() = importLauncher.launch(arrayOf("application/json", "text/plain", "application/octet-stream"))

    override fun setLightSystemBars(light: Boolean) {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = light
            isAppearanceLightNavigationBars = light
        }
    }

    override fun requestAndroidPermissions(kinds: List<String>, result: (Boolean) -> Unit) {
        val needed = kinds.flatMap {
            when (it) {
                "camera" -> listOf(Manifest.permission.CAMERA)
                "microphone" -> listOf(Manifest.permission.RECORD_AUDIO)
                "location" -> listOf(Manifest.permission.ACCESS_COARSE_LOCATION, Manifest.permission.ACCESS_FINE_LOCATION)
                else -> emptyList()
            }
        }.filter { ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED }
        if (needed.isEmpty()) { result(true); return }
        permissionResult?.invoke(false)
        permissionResult = { granted ->
            // Approximate location alone is enough for a web page.
            result(granted || (kinds == listOf("location") &&
                ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED))
        }
        permissionLauncher.launch(needed.toTypedArray())
    }

    override fun toast(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }
}

/** Reads at most [limit] bytes (InputStream.readNBytes needs API 33). */
private fun java.io.InputStream.readNBytesCompat(limit: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buf = ByteArray(64 * 1024)
    while (out.size() < limit) {
        val n = read(buf, 0, minOf(buf.size, limit - out.size()))
        if (n < 0) break
        out.write(buf, 0, n)
    }
    return out.toByteArray()
}
