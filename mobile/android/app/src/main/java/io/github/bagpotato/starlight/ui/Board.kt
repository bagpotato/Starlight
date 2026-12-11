package io.github.bagpotato.starlight.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.AspectRatio
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.SuggestionChipDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import io.github.bagpotato.starlight.Sheet
import io.github.bagpotato.starlight.StarlightViewModel
import io.github.bagpotato.starlight.data.AppState
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.CardKind
import io.github.bagpotato.starlight.data.Space
import io.github.bagpotato.starlight.data.pack
import io.github.bagpotato.starlight.web.TabState
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.displayHost
import io.github.bagpotato.starlight.widgets.WidgetBody
import kotlinx.coroutines.delay
import kotlin.math.abs
import kotlin.math.roundToInt

private val GAP = 12.dp
private val PAD = 14.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SpacesTab(state: AppState, vm: StarlightViewModel, engine: WebEngine, bottomPadding: Dp, onFabVisible: (Boolean) -> Unit) {
    val space = state.activeSpace
    var refreshing by remember { mutableStateOf(false) }
    LaunchedEffect(refreshing) {
        if (refreshing) { delay(900); refreshing = false }
    }
    // FAB hides while scrolling down, comes back on the way up.
    val fabConnection = remember {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (available.y < -6f) onFabVisible(false) else if (available.y > 6f) onFabVisible(true)
                return Offset.Zero
            }
        }
    }
    val scroll = rememberScrollState()
    LaunchedEffect(vm.scrollTopRequest) { if (vm.scrollTopRequest > 0) scroll.animateScrollTo(0) }
    LaunchedEffect(space.id) { onFabVisible(true); scroll.scrollTo(0) }

    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            if (!vm.editMode) {
                refreshing = true
                vm.refreshBoard()
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        Column(Modifier.fillMaxSize().nestedScroll(fabConnection).verticalScroll(scroll)) {
            if (space.gridCards.isEmpty()) {
                EmptySpace(space, onOpen = { vm.openUrl(it) }, onAdd = { vm.sheet = Sheet.AddToSpace })
            } else {
                Board(space, state, vm, engine)
            }
            Spacer(Modifier.height(bottomPadding))
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Board(space: Space, state: AppState, vm: StarlightViewModel, engine: WebEngine) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = PAD, vertical = 6.dp)) {
        // xs: 2 columns in portrait phones; sm: 4 columns on landscape and tablets.
        val cols = if (maxWidth >= 560.dp) 4 else 2
        val density = LocalDensity.current
        val cell = (maxWidth - GAP * (cols - 1)) / cols
        val cellPx = with(density) { cell.toPx() }
        val gapPx = with(density) { GAP.toPx() }
        val cards = space.gridCards
        val placements = remember(cards, cols) { pack(cards, cols) }
        val rows = placements.maxOfOrNull { it.third + it.first.size.h } ?: 0
        val positions = placements.associate { (c, x, y) -> c.id to IntOffset((x * (cellPx + gapPx)).roundToInt(), (y * (cellPx + gapPx)).roundToInt()) }
        val latestPositions by rememberUpdatedState(positions)
        val latestPlacements by rememberUpdatedState(placements)
        var dragId by remember { mutableStateOf<String?>(null) }
        var dragPos by remember { mutableStateOf(Offset.Zero) }
        var lastTarget by remember { mutableStateOf<String?>(null) }

        val wobble = rememberInfiniteTransition(label = "wobble").animateFloat(
            -0.8f, 0.8f, infiniteRepeatable(tween(140), RepeatMode.Reverse), label = "w",
        )

        Box(Modifier.fillMaxWidth().height(cell * rows + GAP * (rows - 1).coerceAtLeast(0))) {
            placements.forEachIndexed { index, (card, _, _) ->
                key(card.id) {
                    val target = positions[card.id] ?: IntOffset.Zero
                    val anim = remember { Animatable(target, IntOffset.VectorConverter) }
                    val dragging = dragId == card.id
                    LaunchedEffect(target, dragging) {
                        if (!dragging) anim.animateTo(target, spring(dampingRatio = 0.78f, stiffness = 420f))
                    }
                    val w = cell * card.size.w.coerceAtMost(cols) + GAP * (card.size.w.coerceAtMost(cols) - 1)
                    val h = cell * card.size.h + GAP * (card.size.h - 1)
                    val wPx = with(density) { w.toPx() }
                    val hPx = with(density) { h.toPx() }
                    Box(
                        Modifier
                            .zIndex(if (dragging) 1f else 0f)
                            .offset { if (dragging) IntOffset(dragPos.x.roundToInt(), dragPos.y.roundToInt()) else anim.value }
                            .size(w, h)
                            .graphicsLayer {
                                if (dragging) { scaleX = 1.05f; scaleY = 1.05f; shadowElevation = 24f }
                            }
                            .then(if (vm.editMode && !dragging) Modifier.rotate(if (index % 2 == 0) wobble.value else -wobble.value) else Modifier)
                            .then(
                                if (vm.editMode) Modifier.pointerInput(card.id) {
                                    detectDragGestures(
                                        onDragStart = {
                                            dragId = card.id
                                            val p = latestPositions[card.id] ?: IntOffset.Zero
                                            dragPos = Offset(p.x.toFloat(), p.y.toFloat())
                                            lastTarget = null
                                        },
                                        onDragEnd = { dragId = null },
                                        onDragCancel = { dragId = null },
                                    ) { change, amount ->
                                        change.consume()
                                        dragPos += amount
                                        val center = dragPos + Offset(wPx / 2, hPx / 2)
                                        val hit = latestPlacements.firstOrNull { (c, _, _) ->
                                            val p = latestPositions[c.id] ?: return@firstOrNull false
                                            val cw = c.size.w * cellPx + (c.size.w - 1) * gapPx
                                            val ch = c.size.h * cellPx + (c.size.h - 1) * gapPx
                                            c.id != card.id && center.x in p.x.toFloat()..(p.x + cw) && center.y in p.y.toFloat()..(p.y + ch)
                                        }?.first
                                        if (hit != null && hit.id != lastTarget) {
                                            lastTarget = hit.id
                                            vm.store.moveCardTo(card.id, hit.id)
                                        }
                                    }
                                } else Modifier,
                            ),
                    ) {
                        BentoTile(
                            card = card,
                            space = space,
                            state = state,
                            vm = vm,
                            engine = engine,
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BentoTile(card: Card, space: Space, state: AppState, vm: StarlightViewModel, engine: WebEngine) {
    val shape = RoundedCornerShape(22.dp)
    val edit = vm.editMode
    val label = when (card.kind) {
        CardKind.WEB -> card.title.ifBlank { displayHost(card.url) }
        CardKind.WIDGET -> card.widget?.label ?: "Widget"
        CardKind.GROUP -> "Grupo ${card.title}"
    }
    Box(
        Modifier
            .fillMaxSize()
            .glass(shape, fill = Sl.card.copy(alpha = if (Sl.dark) 0.86f else 0.92f), elevation = 2.dp)
            .combinedClickable(
                enabled = !edit,
                onClickLabel = if (card.isGroup) "Abrir grupo" else if (card.isWeb) "Abrir a pantalla completa" else null,
                onLongClickLabel = "Opciones de tarjeta",
                onClick = {
                    when (card.kind) {
                        CardKind.WEB -> vm.focus(card.id)
                        CardKind.GROUP -> vm.sheet = Sheet.Group(card.id)
                        CardKind.WIDGET -> Unit
                    }
                },
                onLongClick = { vm.sheet = Sheet.CardMenu(card.id) },
            )
            .semantics {
                contentDescription = label + if (card.pinned) ", fijada" else ""
                customActions = listOf(
                    CustomAccessibilityAction("Opciones") { vm.sheet = Sheet.CardMenu(card.id); true },
                    CustomAccessibilityAction("Cambiar tamaño") { vm.store.cycleCardSize(card.id); true },
                )
            },
    ) {
        when (card.kind) {
            CardKind.WEB -> WebTileContent(card, engine.tab(card.id), space.private)
            CardKind.WIDGET -> WidgetBody(
                card = card, repo = vm.widgets, interactive = !edit,
                onUpdate = { vm.updateWidget(card, it) },
                onOpenUrl = { vm.openUrl(it) },
            )
            CardKind.GROUP -> GroupTileContent(card, space, engine)
        }
        if (card.pinned && !edit) {
            Icon(
                Icons.Rounded.PushPin, null, tint = Sl.accentInk,
                modifier = Modifier.align(Alignment.TopStart).padding(8.dp).size(16.dp)
                    .clip(CircleShape).background(Sl.glassStrong).padding(2.dp),
            )
        }
        if (edit) {
            Box(Modifier.fillMaxSize().background(Sl.canvas.copy(alpha = 0.18f)))
            Box(
                Modifier.align(Alignment.TopEnd).padding(6.dp).size(30.dp).clip(CircleShape).background(Sl.danger)
                    .clickable(onClickLabel = "Cerrar tarjeta") { vm.closeCard(card.id) },
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Rounded.Close, "Cerrar tarjeta", tint = Color.White, modifier = Modifier.size(18.dp)) }
            Row(
                Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(14.dp)).background(Sl.accent)
                    .clickable(onClickLabel = "Cambiar tamaño") { vm.store.cycleCardSize(card.id) }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.AspectRatio, null, tint = Color.White, modifier = Modifier.size(14.dp))
                Text(" ${card.size.label}", color = Color.White, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun WebTileContent(card: Card, tab: TabState, private: Boolean) {
    val host = displayHost(card.url)
    val thumb = tab.thumbnail
    Box(Modifier.fillMaxSize()) {
        if (thumb != null) {
            Image(thumb, null, contentScale = ContentScale.Crop, alignment = Alignment.TopCenter, modifier = Modifier.fillMaxSize())
        } else {
            Placeholder(host, tab.favicon)
        }
        if (tab.mediaPlaying) {
            Icon(
                Icons.AutoMirrored.Rounded.VolumeUp, "Reproduciendo", tint = Color.White,
                modifier = Modifier.align(Alignment.TopEnd).padding(8.dp).clip(CircleShape).background(Sl.accent).padding(4.dp).size(14.dp),
            )
        }
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                .background(Brush.verticalGradient(listOf(Color.Transparent, Sl.scrim.copy(alpha = 0.9f), Sl.scrim)))
                .padding(start = 10.dp, end = 10.dp, top = 30.dp, bottom = 9.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Favicon(host, tab.favicon, 18.dp)
                Spacer(Modifier.width(7.dp))
                Text(card.title.ifBlank { host }, color = Color.White, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (private) Icon(Icons.Rounded.Lock, "Privada", tint = Color(0xFFC9B8FF), modifier = Modifier.size(13.dp))
            }
            Text(
                card.pill.ifBlank { host }, color = Color.White.copy(alpha = 0.9f), fontSize = 10.sp, maxLines = 1,
                modifier = Modifier.padding(top = 4.dp).clip(RoundedCornerShape(8.dp)).background(Color.White.copy(alpha = 0.16f)).padding(horizontal = 6.dp, vertical = 1.dp),
            )
        }
    }
}

@Composable
private fun GroupTileContent(card: Card, space: Space, engine: WebEngine) {
    val children = space.children(card.id)
    Column(Modifier.fillMaxSize().padding(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Rounded.Folder, null, tint = Sl.accentInk, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text(card.title, color = Sl.ink, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text("${children.size}", color = Sl.inkSoft, fontSize = 12.sp)
        }
        Spacer(Modifier.height(8.dp))
        if (children.isEmpty()) {
            Text("Vacío. Mueve tarjetas aquí desde su menú.", color = Sl.inkSoft, fontSize = 12.sp)
        } else {
            val shown = children.take(if (card.size.h > 1) 4 else 2)
            shown.chunked(2).forEach { row ->
                Row(Modifier.fillMaxWidth().weight(1f).padding(vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    row.forEach { child ->
                        val host = displayHost(child.url)
                        Column(
                            Modifier.weight(1f).fillMaxSize().clip(RoundedCornerShape(12.dp)).background(Sl.cell.copy(alpha = 0.7f)).padding(8.dp),
                            verticalArrangement = Arrangement.SpaceBetween,
                        ) {
                            if (child.isWeb) Favicon(host, engine.tab(child.id).favicon, 20.dp)
                            else Text(child.widget?.label?.take(1) ?: "•", color = Sl.accentInk, fontWeight = FontWeight.Bold)
                            Text(child.title.ifBlank { host }, color = Sl.ink, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

@Composable
private fun Placeholder(host: String, favicon: ImageBitmap?) {
    val hue = (abs(host.hashCode()) % 360).toFloat()
    Box(
        Modifier.fillMaxSize().background(
            Brush.linearGradient(listOf(Color.hsl(hue, 0.55f, 0.36f), Color.hsl((hue + 40f) % 360f, 0.45f, 0.18f))),
        ),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.padding(bottom = 30.dp)) { Favicon(host, favicon, 40.dp) }
    }
}

@Composable
fun Favicon(host: String, bitmap: ImageBitmap?, size: Dp) {
    if (bitmap != null) {
        Image(bitmap, null, Modifier.size(size).clip(RoundedCornerShape(size / 4)))
    } else {
        val hue = (abs(host.hashCode()) % 360).toFloat()
        Box(
            Modifier.size(size).clip(CircleShape).background(Color.hsl(hue, 0.6f, 0.55f)),
            contentAlignment = Alignment.Center,
        ) {
            Text(host.firstOrNull()?.uppercase() ?: "•", color = Color.White, fontWeight = FontWeight.Bold, fontSize = (size.value * 0.5f).sp)
        }
    }
}

private val SUGGESTIONS = listOf(
    "Wikipedia" to "https://es.wikipedia.org/",
    "YouTube" to "https://www.youtube.com/",
    "GitHub" to "https://github.com/",
    "Mapas" to "https://www.openstreetmap.org/",
)

@Composable
private fun EmptySpace(space: Space, onOpen: (String) -> Unit, onAdd: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 32.dp).padding(top = 90.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(72.dp).glass(CircleShape).clickable(onClick = onAdd), contentAlignment = Alignment.Center) {
            Icon(if (space.private) Icons.Rounded.Lock else Icons.Rounded.Folder, null, tint = if (space.private) Sl.private else Sl.accentInk, modifier = Modifier.size(30.dp))
        }
        Spacer(Modifier.height(16.dp))
        Text(if (space.private) "Espacio privado" else "Este cielo está vacío", color = Sl.ink, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(6.dp))
        Text(
            if (space.private) "Sin historial ni almacenamiento persistente. Todo se borra al cerrar la app."
            else "Pulsa + para añadir una web, un widget o un grupo.",
            color = Sl.inkSoft, fontSize = 14.sp, textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(18.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SUGGESTIONS.take(3).forEach { (label, url) ->
                SuggestionChip(
                    onClick = { onOpen(url) }, label = { Text(label) },
                    colors = SuggestionChipDefaults.suggestionChipColors(containerColor = Sl.glassStrong, labelColor = Sl.ink),
                )
            }
        }
    }
}
