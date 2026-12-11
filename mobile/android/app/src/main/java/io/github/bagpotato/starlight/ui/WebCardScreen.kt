package io.github.bagpotato.starlight.ui

import android.view.ViewGroup
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import io.github.bagpotato.starlight.AppActions
import io.github.bagpotato.starlight.Sheet
import io.github.bagpotato.starlight.StarlightViewModel
import io.github.bagpotato.starlight.data.AppState
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.Space
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.displayHost
import io.github.bagpotato.starlight.web.resolveInput
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@Composable
fun WebCardScreen(
    card: Card,
    space: Space,
    state: AppState,
    vm: StarlightViewModel,
    engine: WebEngine,
    actions: AppActions,
    bottomInset: Dp,
) {
    val tab = engine.tab(card.id)
    val url = tab.url.ifBlank { card.url }
    var editing by remember { mutableStateOf(false) }
    val focusManager = LocalFocusManager.current
    val inset by animateDpAsState(bottomInset, label = "inset")
    val accent = if (space.private) Sl.private else Sl.accentInk
    val siblings = space.webCards

    BackHandler {
        val view = engine.peek(card.id)
        when {
            actions.exitFullscreen() -> Unit
            editing -> { editing = false; focusManager.clearFocus() }
            view != null && view.canGoBack() -> view.goBack()
            else -> vm.closeFocus()
        }
    }

    Column(Modifier.fillMaxSize().background(Sl.canvas).statusBarsPadding().padding(bottom = inset).imePadding()) {
        Box(Modifier.fillMaxWidth().height(2.dp)) {
            if (tab.loading) {
                LinearProgressIndicator(
                    progress = { tab.progress / 100f }, modifier = Modifier.fillMaxSize(),
                    color = accent, trackColor = Color.Transparent, drawStopIndicator = {},
                )
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            if (tab.crashed) {
                Column(Modifier.align(Alignment.Center).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("La página dejó de responder", color = Sl.ink, fontSize = 18.sp)
                    Spacer(Modifier.height(12.dp))
                    Button(onClick = { tab.crashed = false }) { Text("Reintentar") }
                }
            } else {
                val refreshColor = Sl.accent.toArgb()
                key(card.id) {
                    AndroidView(
                        factory = { ctx ->
                            SwipeRefreshLayout(ctx).apply {
                                val web = engine.obtain(card, space.private)
                                (web.parent as? ViewGroup)?.removeView(web)
                                addView(web, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                                // Only from the very top of the page, never mid-scroll.
                                setOnChildScrollUpCallback { _, child -> (child?.canScrollVertically(-1) ?: false) || web.scrollY > 0 }
                                setOnRefreshListener { web.reload() }
                            }
                        },
                        update = { srl ->
                            srl.setColorSchemeColors(refreshColor)
                            if (!tab.loading) srl.isRefreshing = false
                        },
                        onRelease = { it.removeAllViews() },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
        UrlDock(
            url = url,
            private = space.private,
            blocked = tab.blocked,
            compact = tab.chromeCollapsed && !editing,
            editing = editing,
            media = tab.mediaPlaying,
            muted = tab.mediaMuted,
            accent = accent,
            onBack = vm::closeFocus,
            onExpand = { tab.chromeCollapsed = false },
            onStartEdit = { editing = true },
            onSubmit = { text ->
                editing = false
                focusManager.clearFocus()
                engine.load(card.id, resolveInput(text, state.settings.searchEngine))
            },
            onSwipe = { dir ->
                val i = siblings.indexOfFirst { it.id == card.id }
                val next = siblings.getOrNull(i + dir)
                if (next != null) { engine.capture(card.id); vm.focus(next.id) }
            },
            onAudio = { engine.setMuted(card.id, !tab.mediaMuted) },
            onMenu = { vm.sheet = Sheet.Menu },
        )
    }
}

@Composable
private fun UrlDock(
    url: String,
    private: Boolean,
    blocked: Int,
    compact: Boolean,
    editing: Boolean,
    media: Boolean,
    muted: Boolean,
    accent: Color,
    onBack: () -> Unit,
    onExpand: () -> Unit,
    onStartEdit: () -> Unit,
    onSubmit: (String) -> Unit,
    onSwipe: (Int) -> Unit,
    onAudio: () -> Unit,
    onMenu: () -> Unit,
) {
    val secure = url.startsWith("https://")
    AnimatedContent(compact, label = "dock") { small ->
        if (small) {
            // Compact reading mode: just the host; tap to bring the chrome back.
            Row(
                Modifier.fillMaxWidth().height(30.dp).background(Sl.canvasSubtle).clickable(onClickLabel = "Mostrar barra", onClick = onExpand),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = androidx.compose.foundation.layout.Arrangement.Center,
            ) {
                Icon(if (secure || private) Icons.Rounded.Lock else Icons.Rounded.Info, null, tint = if (private) Sl.private else Sl.inkSoft, modifier = Modifier.size(11.dp))
                Text(" ${displayHost(url)}", color = Sl.inkSoft, fontSize = 12.sp, maxLines = 1)
            }
        } else {
            val scope = rememberCoroutineScope()
            val drag = remember { Animatable(0f) }
            Row(
                Modifier.fillMaxWidth().background(Sl.canvasSubtle).padding(horizontal = 8.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Volver al tablero", onClick = onBack)
                Spacer(Modifier.width(8.dp))
                Row(
                    Modifier
                        .weight(1f)
                        .offset { IntOffset(drag.value.roundToInt(), 0) }
                        .height(44.dp)
                        .glass(RoundedCornerShape(22.dp), fill = Sl.card)
                        .then(
                            if (editing) Modifier else Modifier
                                .pointerInput(Unit) {
                                    detectHorizontalDragGestures(
                                        onDragEnd = {
                                            val d = drag.value
                                            if (d < -70f) onSwipe(1) else if (d > 70f) onSwipe(-1)
                                            scope.launch { drag.animateTo(0f) }
                                        },
                                        onDragCancel = { scope.launch { drag.animateTo(0f) } },
                                    ) { change, dx -> change.consume(); scope.launch { drag.snapTo((drag.value + dx * 0.5f).coerceIn(-100f, 100f)) } }
                                }
                                .clickable(onClickLabel = "Editar dirección", onClick = onStartEdit),
                        )
                        .semantics { contentDescription = "Dirección ${displayHost(url)}. Toca para editar; desliza para cambiar de tarjeta" }
                        .padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        if (secure || private) Icons.Rounded.Lock else Icons.Rounded.Info,
                        null, tint = if (private) Sl.private else if (secure) Sl.inkSoft else Sl.warning, modifier = Modifier.size(15.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                    if (editing) {
                        val requester = remember { FocusRequester() }
                        var value by remember { mutableStateOf(TextFieldValue(url, TextRange(0, url.length))) }
                        BasicTextField(
                            value = value, onValueChange = { value = it }, singleLine = true,
                            textStyle = TextStyle(color = Sl.ink, fontSize = 15.sp, fontFamily = Onest),
                            cursorBrush = SolidColor(accent),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go, autoCorrectEnabled = false),
                            keyboardActions = KeyboardActions(onGo = { onSubmit(value.text) }),
                            modifier = Modifier.weight(1f).focusRequester(requester),
                        )
                        LaunchedEffect(Unit) { requester.requestFocus() }
                    } else {
                        Text(displayHost(url).ifBlank { url }, color = Sl.ink, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        if (private) Text("Privado", color = Sl.private, fontSize = 11.sp, modifier = Modifier.padding(start = 6.dp))
                        if (blocked > 0) {
                            Spacer(Modifier.width(8.dp))
                            Icon(Icons.Rounded.Shield, "Bloqueados", tint = Sl.success, modifier = Modifier.size(13.dp))
                            Text("$blocked", color = Sl.success, fontSize = 12.sp, modifier = Modifier.padding(start = 2.dp))
                        }
                    }
                }
                if (media) {
                    Spacer(Modifier.width(8.dp))
                    CircleButton(
                        if (muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                        if (muted) "Activar sonido" else "Silenciar", active = !muted, onClick = onAudio,
                    )
                }
                Spacer(Modifier.width(8.dp))
                CircleButton(Icons.Rounded.MoreHoriz, "Menú de página", onClick = onMenu)
            }
        }
    }
}
