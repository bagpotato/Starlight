package io.github.bagpotato.starlight.ui

import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Bookmark
import androidx.compose.material.icons.rounded.BookmarkAdd
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.bagpotato.starlight.AppActions
import io.github.bagpotato.starlight.LibraryTab
import io.github.bagpotato.starlight.StarlightViewModel
import io.github.bagpotato.starlight.data.AiProvider
import io.github.bagpotato.starlight.data.AppState
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.web.DownloadStatus
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.displayHost
import io.github.bagpotato.starlight.web.engineById
import kotlinx.coroutines.delay
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private val ES = Locale.forLanguageTag("es-ES")

// --- Explorar ---------------------------------------------------------------

@Composable
fun ExploreTab(state: AppState, vm: StarlightViewModel, engine: WebEngine, actions: AppActions, bottomPadding: Dp) {
    var query by remember { mutableStateOf("") }
    val requester = remember { FocusRequester() }
    val focusManager = androidx.compose.ui.platform.LocalFocusManager.current
    // Leaving for a page: drop the keyboard so it does not cover the web card.
    val go: (() -> Unit) -> Unit = { action -> focusManager.clearFocus(); action(); query = "" }
    LaunchedEffect(vm.omniboxRequest) { if (vm.omniboxRequest > 0) requester.requestFocus() }
    val engineLabel = engineById(state.settings.searchEngine).label
    val space = state.activeSpace
    val open = space.webCards

    val suggestions = remember(query, state.bookmarks, state.history) {
        val q = query.trim().lowercase()
        if (q.isEmpty()) emptyList()
        else (state.bookmarks.map { Triple(it.url, it.title, true) } + state.history.map { Triple(it.url, it.title, false) })
            .filter { (u, t, _) -> u.lowercase().contains(q) || t.lowercase().contains(q) }
            .distinctBy { it.first }.take(8)
    }

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 4.dp, bottom = bottomPadding)) {
        item {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                singleLine = true,
                placeholder = { Text("Busca en $engineLabel o escribe una URL") },
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, "Borrar") } },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go, autoCorrectEnabled = false),
                keyboardActions = KeyboardActions(onGo = { val q = query; go { vm.openInput(q) } }),
                shape = RoundedCornerShape(26.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedContainerColor = Sl.glassStrong, unfocusedContainerColor = Sl.glassStrong,
                    focusedBorderColor = Sl.accent, unfocusedBorderColor = Sl.border,
                ),
                modifier = Modifier.fillMaxWidth().focusRequester(requester),
            )
            Spacer(Modifier.height(10.dp))
        }
        if (query.isNotBlank()) {
            item {
                ListRow(Icons.Rounded.Search, "Ir a «${query.trim()}»", engineLabel, onClick = { val q = query; go { vm.openInput(q) } })
            }
            items(suggestions, key = { "s-" + it.first }) { (url, title, bm) ->
                ListRow(if (bm) Icons.Rounded.Bookmark else Icons.Rounded.History, title.ifBlank { url }, displayHost(url), onClick = { go { vm.openUrl(url) } })
            }
        } else {
            item {
                SectionLabel("Tarjetas web de «${space.name}» · ${open.size}")
            }
            if (open.isEmpty()) item { EmptyNote("No hay tarjetas web en este espacio. Escribe arriba para abrir una.") }
            items(open, key = { it.id }) { card ->
                SwipeRow(
                    onDelete = { vm.closeCard(card.id) },
                    onShare = { actions.share(card.url, card.title) },
                    start = io.github.bagpotato.starlight.ui.SwipeStart(if (card.pinned) "Desfijar" else "Fijar", Icons.Rounded.PushPin) { vm.togglePin(card) },
                    modifier = Modifier.padding(vertical = 3.dp),
                ) { OpenCardRow(card, engine, onClick = { vm.focus(card.id) }) }
            }
        }
    }
}

@Composable
private fun OpenCardRow(card: Card, engine: WebEngine, onClick: () -> Unit) {
    val tab = engine.tab(card.id)
    val host = displayHost(card.url)
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(width = 64.dp, height = 48.dp).clip(RoundedCornerShape(10.dp)).background(Sl.cell)) {
            val thumb = tab.thumbnail
            if (thumb != null) Image(thumb, null, contentScale = ContentScale.Crop, alignment = Alignment.TopCenter, modifier = Modifier.fillMaxSize())
            else Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Favicon(host, tab.favicon, 24.dp) }
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(card.title.ifBlank { host }, color = Sl.ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (engine.isLive(card.id)) {
                    Box(Modifier.size(7.dp).clip(CircleShape).background(Sl.success))
                    Spacer(Modifier.width(5.dp))
                }
                Text(host, color = Sl.inkSoft, fontSize = 12.sp, maxLines = 1)
            }
        }
        if (card.pinned) Icon(Icons.Rounded.PushPin, "Fijada", tint = Sl.accentInk, modifier = Modifier.size(16.dp))
        if (tab.mediaPlaying) Icon(Icons.AutoMirrored.Rounded.VolumeUp, "Reproduciendo", tint = Sl.accentInk, modifier = Modifier.padding(start = 6.dp).size(16.dp))
    }
}

// --- Biblioteca -------------------------------------------------------------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryTab(state: AppState, vm: StarlightViewModel, actions: AppActions, bottomPadding: Dp) {
    var refreshing by remember { mutableStateOf(false) }
    LaunchedEffect(refreshing) { if (refreshing) { vm.pollDownloads(); delay(700); refreshing = false } }
    LaunchedEffect(Unit) { vm.pollDownloads() }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            LibraryTab.entries.forEach { t ->
                val badge = if (t == LibraryTab.DOWNLOADS && vm.downloads.inProgress > 0) " · ${vm.downloads.inProgress}" else ""
                FilterChip(
                    selected = vm.libraryTab == t,
                    onClick = { vm.libraryTab = t },
                    label = { Text(t.label + badge) },
                    colors = FilterChipDefaults.filterChipColors(containerColor = Sl.glassStrong, selectedContainerColor = Sl.accentSoft, selectedLabelColor = Sl.accentInk),
                )
            }
        }
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { refreshing = true }, modifier = Modifier.weight(1f)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 6.dp, bottom = bottomPadding)) {
                when (vm.libraryTab) {
                    LibraryTab.BOOKMARKS -> {
                        val list = state.bookmarks.sortedByDescending { it.pinned }
                        if (list.isEmpty()) item { EmptyNote("Aún no hay marcadores. Toca ☆ en una página o desliza a la derecha en el historial.") }
                        items(list, key = { "b-" + it.url }) { b ->
                            SwipeRow(
                                onDelete = { vm.deleteBookmark(b.url) },
                                onShare = { actions.share(b.url, b.title) },
                                start = SwipeStart(if (b.pinned) "Desfijar" else "Fijar", Icons.Rounded.PushPin) { vm.store.setBookmarkPinned(b.url, !b.pinned) },
                                modifier = Modifier.padding(vertical = 2.dp),
                            ) {
                                ListRow(
                                    if (b.pinned) Icons.Rounded.PushPin else Icons.Rounded.Bookmark, b.title.ifBlank { b.url }, displayHost(b.url),
                                    onClick = { vm.openUrl(b.url) },
                                )
                            }
                        }
                    }
                    LibraryTab.HISTORY -> {
                        if (state.history.isEmpty()) item { EmptyNote("El historial está vacío. Los espacios privados no lo guardan.") }
                        else item {
                            TextButton(onClick = vm.store::clearHistory) { Text("Borrar todo el historial", color = Sl.danger) }
                        }
                        items(state.history, key = { "h-${it.url}@${it.visitedAt}" }) { h ->
                            SwipeRow(
                                onDelete = { vm.deleteHistory(h) },
                                onShare = { actions.share(h.url, h.title) },
                                start = SwipeStart("Guardar", Icons.Rounded.BookmarkAdd) { vm.saveToBookmarks(h.url, h.title) },
                                modifier = Modifier.padding(vertical = 2.dp),
                            ) {
                                ListRow(
                                    Icons.Rounded.History, h.title.ifBlank { h.url },
                                    "${displayHost(h.url)} · ${SimpleDateFormat("d MMM, HH:mm", ES).format(Date(h.visitedAt))}",
                                    onClick = { vm.openUrl(h.url) },
                                )
                            }
                        }
                    }
                    LibraryTab.DOWNLOADS -> {
                        if (state.downloads.isEmpty()) item { EmptyNote("Las descargas que inicies aparecerán aquí.") }
                        items(state.downloads, key = { "d-" + it.systemId }) { d ->
                            val st = vm.downloads.status[d.systemId]
                            SwipeRow(
                                onDelete = { vm.deleteDownload(d.systemId) },
                                onShare = st?.localUri?.let { uri -> { actions.shareFile(uri, d.mime) } },
                                start = st?.localUri?.let { uri -> SwipeStart("Compartir", Icons.Rounded.Share) { actions.shareFile(uri, d.mime) } },
                                modifier = Modifier.padding(vertical = 2.dp),
                            ) {
                                DownloadRow(d.title, st, onClick = { st?.localUri?.let { actions.openFile(it, d.mime) } })
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DownloadRow(title: String, st: DownloadStatus?, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(
            if (st?.state == DownloadStatus.State.FAILED) Icons.Rounded.ErrorOutline else Icons.Rounded.Download, null,
            tint = when (st?.state) {
                DownloadStatus.State.FAILED -> Sl.danger
                DownloadStatus.State.DONE -> Sl.success
                else -> Sl.accentInk
            },
        )
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = Sl.ink, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            when (st?.state) {
                DownloadStatus.State.RUNNING -> {
                    LinearProgressIndicator(progress = { st.progress }, modifier = Modifier.fillMaxWidth().padding(top = 6.dp), color = Sl.accent, trackColor = Sl.cell)
                    Text("${formatBytes(st.bytes)} de ${if (st.total > 0) formatBytes(st.total) else "?"}", color = Sl.inkSoft, fontSize = 12.sp)
                }
                DownloadStatus.State.DONE -> Text("Completada · ${formatBytes(st.total)}", color = Sl.inkSoft, fontSize = 12.sp)
                DownloadStatus.State.FAILED -> Text("Falló", color = Sl.danger, fontSize = 12.sp)
                DownloadStatus.State.GONE -> Text("El archivo ya no existe", color = Sl.inkSoft, fontSize = 12.sp)
                null -> Text("…", color = Sl.inkSoft, fontSize = 12.sp)
            }
        }
    }
}

fun formatBytes(b: Long): String = when {
    b >= 1L shl 30 -> "%.1f GB".format(ES, b / (1L shl 30).toDouble())
    b >= 1L shl 20 -> "%.1f MB".format(ES, b / (1L shl 20).toDouble())
    b >= 1L shl 10 -> "%d KB".format(ES, b / (1L shl 10))
    else -> "$b B"
}

@Composable
fun ListRow(icon: ImageVector?, title: String, subtitle: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 11.dp), verticalAlignment = Alignment.CenterVertically) {
        if (icon != null) {
            Icon(icon, null, tint = Sl.inkSoft, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(14.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, color = Sl.ink, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subtitle, color = Sl.inkSoft, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
fun SectionLabel(text: String) {
    Text(text.uppercase(ES), color = Sl.accentInk, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.sp,
        modifier = Modifier.padding(start = 4.dp, top = 14.dp, bottom = 6.dp))
}

@Composable
fun EmptyNote(text: String) {
    Text(text, color = Sl.inkSoft, fontSize = 14.sp, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(28.dp))
}

// --- IA ---------------------------------------------------------------------

/**
 * Docked assistant, as on desktop: the provider's own web app (the user's account),
 * in a normal (non-private) WebView. Locked while the active space is private.
 */
@Composable
fun AiTab(state: AppState, vm: StarlightViewModel, engine: WebEngine, bottomPadding: Dp) {
    val provider = state.settings.aiProvider
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            BrandMark(Modifier.size(34.dp))
            Spacer(Modifier.width(10.dp))
            Text("Asistente", color = Sl.ink, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            AiProvider.entries.forEach { p ->
                FilterChip(
                    selected = provider == p,
                    onClick = { vm.store.updateSettings { it.copy(aiProvider = p) } },
                    label = { Text(p.label) },
                    modifier = Modifier.padding(start = 6.dp),
                    colors = FilterChipDefaults.filterChipColors(containerColor = Sl.glassStrong, selectedContainerColor = Sl.accentSoft, selectedLabelColor = Sl.accentInk),
                )
            }
            if (!state.activeSpace.private) {
                IconButton(onClick = { engine.peek(WebEngine.AI_ID)?.reload() }) { Icon(Icons.Rounded.Refresh, "Recargar", tint = Sl.ink) }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth().padding(bottom = bottomPadding)) {
            if (state.activeSpace.private) {
                Column(Modifier.align(Alignment.Center).padding(36.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.size(72.dp).clip(CircleShape).background(Sl.privateSoft), contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Lock, null, tint = Sl.private, modifier = Modifier.size(32.dp))
                    }
                    Spacer(Modifier.height(14.dp))
                    Text("IA bloqueada en espacios privados", color = Sl.ink, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Así nada de esta sesión sale hacia un asistente con tu cuenta. Cambia a un espacio normal para usarla.",
                        color = Sl.inkSoft, fontSize = 14.sp, textAlign = TextAlign.Center,
                    )
                }
            } else {
                val tab = engine.aiTab
                if (tab.loading) LinearProgressIndicator(progress = { tab.progress / 100f }, modifier = Modifier.fillMaxWidth().height(2.dp), color = Sl.accent, trackColor = Color.Transparent)
                AndroidView(
                    factory = { ctx ->
                        FrameLayout(ctx).apply {
                            val web = engine.obtainAi(provider.url)
                            (web.parent as? ViewGroup)?.removeView(web)
                            addView(web, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                        }
                    },
                    update = { engine.obtainAi(provider.url) },
                    onRelease = { it.removeAllViews() },
                    modifier = Modifier.fillMaxSize().padding(top = 2.dp),
                )
            }
        }
    }
}
