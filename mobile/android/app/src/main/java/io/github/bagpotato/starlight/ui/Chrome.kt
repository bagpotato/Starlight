package io.github.bagpotato.starlight.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Dashboard
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.automirrored.rounded.LibraryBooks
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bagpotato.starlight.R
import io.github.bagpotato.starlight.Tab
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.Space
import io.github.bagpotato.starlight.web.TabState
import io.github.bagpotato.starlight.web.WebPermissionAsk
import io.github.bagpotato.starlight.web.displayHost
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@Composable
fun BrandMark(modifier: Modifier = Modifier) {
    Box(modifier.clip(RoundedCornerShape(30)).background(Color(0xFFF2EEE4)), contentAlignment = Alignment.Center) {
        Image(painterResource(R.drawable.ic_brand_mark), contentDescription = null, modifier = Modifier.fillMaxSize())
    }
}

/** Space pill (tap: selector; swipe sideways: previous/next space) + edit and search. */
@Composable
fun Header(
    space: Space,
    tab: Tab,
    editMode: Boolean,
    blocked: Int,
    adblock: Boolean,
    onPill: () -> Unit,
    onSwipeSpace: (Int) -> Unit,
    onEdit: () -> Unit,
    onSearch: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val drag = remember { Animatable(0f) }
    Row(
        modifier.fillMaxWidth().padding(start = 14.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BrandMark(Modifier.size(34.dp))
        Spacer(Modifier.width(10.dp))
        Row(
            Modifier
                .offset { IntOffset(drag.value.roundToInt(), 0) }
                .widthIn(max = 230.dp)
                .height(40.dp)
                .glass(RoundedCornerShape(20.dp), fill = Sl.glassStrong)
                .pointerInput(Unit) {
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            val d = drag.value
                            if (d < -60f) onSwipeSpace(1) else if (d > 60f) onSwipeSpace(-1)
                            scope.launch { drag.animateTo(0f) }
                        },
                        onDragCancel = { scope.launch { drag.animateTo(0f) } },
                    ) { change, dx -> change.consume(); scope.launch { drag.snapTo((drag.value + dx * 0.5f).coerceIn(-90f, 90f)) } }
                }
                .clickable(onClickLabel = "Cambiar de espacio", onClick = onPill)
                .semantics { contentDescription = "Espacio ${space.name}${if (space.private) ", privado" else ""}. Toca para cambiar; desliza para el siguiente" }
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(10.dp).clip(CircleShape).background(if (space.private) Sl.private else Sl.accent))
            Spacer(Modifier.width(8.dp))
            Text(space.name, color = Sl.ink, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            if (space.private) {
                Spacer(Modifier.width(6.dp))
                Text(
                    "Privado", color = Sl.private, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(Sl.privateSoft).padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
            Icon(Icons.Rounded.ExpandMore, null, tint = Sl.inkSoft, modifier = Modifier.size(18.dp))
        }
        Spacer(Modifier.weight(1f))
        if (adblock && blocked > 0) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(end = 4.dp).semantics { contentDescription = "$blocked rastreadores bloqueados" }) {
                Icon(Icons.Rounded.Shield, null, tint = Sl.success, modifier = Modifier.size(14.dp))
                Text(" $blocked", color = Sl.inkSoft, fontSize = 12.sp)
            }
        }
        if (tab == Tab.SPACES) {
            CircleButton(if (editMode) Icons.Rounded.Check else Icons.Rounded.Edit, if (editMode) "Salir de edición" else "Modo edición", active = editMode, onClick = onEdit)
            Spacer(Modifier.width(6.dp))
        }
        CircleButton(Icons.Rounded.Search, "Buscar o abrir URL", onClick = onSearch)
    }
}

@Composable
fun CircleButton(icon: ImageVector, label: String, active: Boolean = false, size: Dp = 40.dp, onClick: () -> Unit) {
    Box(
        Modifier.size(size)
            .glass(CircleShape, fill = if (active) Sl.accent else Sl.glassStrong)
            .clickable(onClickLabel = label, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, null, tint = if (active) Color.White else Sl.ink, modifier = Modifier.size(20.dp))
    }
}

/** Liquid-glass tab bar: four destinations plus the Menú button (opens a sheet, does not navigate). */
@Composable
fun TabBar(
    current: Tab?,
    privateSpace: Boolean,
    downloads: Int,
    navInset: Dp,
    onSelect: (Tab) -> Unit,
    onMenu: () -> Unit,
) {
    val rimColor by animateColorAsState(if (privateSpace) Sl.private.copy(alpha = 0.6f) else Sl.border, label = "rim")
    // Opaque: content scrolling underneath must not compete with the labels.
    val base = Sl.canvasSubtle
    val fill by animateColorAsState(if (privateSpace) lerpColor(base, Sl.private, 0.10f) else base, label = "fill")
    Row(
        Modifier
            .fillMaxWidth()
            .shadow(12.dp, RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp), clip = false)
            .background(fill, RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp))
            .border(width = 1.dp, color = rimColor, shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp))
            .padding(bottom = navInset)
            .height(TAB_BAR_HEIGHT)
            .padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TabButton(Icons.Rounded.Dashboard, Tab.SPACES.label, current == Tab.SPACES) { onSelect(Tab.SPACES) }
        TabButton(Icons.Rounded.Explore, Tab.EXPLORE.label, current == Tab.EXPLORE) { onSelect(Tab.EXPLORE) }
        TabButton(Icons.AutoMirrored.Rounded.LibraryBooks, Tab.LIBRARY.label, current == Tab.LIBRARY, badge = downloads) { onSelect(Tab.LIBRARY) }
        TabButton(
            if (privateSpace) Icons.Rounded.Lock else Icons.Rounded.AutoAwesome,
            Tab.AI.label, current == Tab.AI, locked = privateSpace,
        ) { onSelect(Tab.AI) }
        TabButton(Icons.Rounded.MoreHoriz, "Menú", false, onClick = onMenu)
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.TabButton(
    icon: ImageVector,
    label: String,
    selected: Boolean,
    badge: Int = 0,
    locked: Boolean = false,
    onClick: () -> Unit,
) {
    val tint by animateColorAsState(if (selected) Sl.accentInk else Sl.inkSoft, label = "tabTint")
    Column(
        Modifier
            .weight(1f)
            .fillMaxSize()
            .clip(RoundedCornerShape(16.dp))
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics {
                this.selected = selected
                contentDescription = label + (if (badge > 0) ", $badge descargas en curso" else "") + (if (locked) ", bloqueado en espacio privado" else "")
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box {
            Box(
                Modifier.clip(RoundedCornerShape(12.dp)).background(if (selected) Sl.accentSoft else Color.Transparent)
                    .padding(horizontal = 14.dp, vertical = 3.dp),
            ) { Icon(icon, null, tint = if (locked) Sl.private else tint, modifier = Modifier.size(22.dp)) }
            if (badge > 0) {
                Text(
                    "$badge", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Bold,
                    modifier = Modifier.align(Alignment.TopEnd).clip(CircleShape).background(Sl.danger).padding(horizontal = 5.dp),
                )
            }
        }
        Text(label, color = tint, fontSize = 11.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1)
    }
}

/** + opens "Añadir al espacio"; in edit mode it becomes a green ✓ Listo pill. */
@Composable
fun Fab(editMode: Boolean, onClick: () -> Unit) {
    AnimatedContent(editMode, label = "fab") { edit ->
        if (edit) {
            Row(
                Modifier.height(56.dp).clip(RoundedCornerShape(28.dp)).background(Sl.success)
                    .clickable(onClickLabel = "Salir del modo edición", onClick = onClick).padding(horizontal = 22.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Check, null, tint = Color.White)
                Spacer(Modifier.width(8.dp))
                Text("Listo", color = Color.White, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
            }
        } else {
            Box(
                Modifier.size(58.dp).glass(RoundedCornerShape(20.dp), fill = Sl.accent, elevation = 10.dp)
                    .clickable(onClickLabel = "Añadir al espacio", onClick = onClick)
                    .semantics { contentDescription = "Añadir al espacio" },
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Rounded.Add, null, tint = Color.White, modifier = Modifier.size(28.dp)) }
        }
    }
}

/** Floats above the tab bar while a card plays audio in the background. */
@Composable
fun MediaPill(card: Card, tab: TabState, onOpen: () -> Unit, onMute: () -> Unit, onStop: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(48.dp)
            .glass(RoundedCornerShape(24.dp), fill = Sl.glassStrong, elevation = 6.dp)
            .clickable(onClickLabel = "Abrir tarjeta", onClick = onOpen)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Favicon(displayHost(card.url), tab.favicon, 22.dp)
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(
                if (tab.mediaMuted) "Audio silenciado" else "Reproduciendo",
                color = Sl.accentInk, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
            )
            Text(card.title.ifBlank { displayHost(card.url) }, color = Sl.ink, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = onMute) {
            Icon(
                if (tab.mediaMuted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                if (tab.mediaMuted) "Activar sonido" else "Silenciar", tint = Sl.ink,
            )
        }
        IconButton(onClick = onStop) { Icon(Icons.Rounded.Close, "Detener", tint = Sl.danger) }
    }
}

@Composable
fun PermissionDialog(ask: WebPermissionAsk, onAnswer: (Boolean) -> Unit) {
    val what = ask.kinds.joinToString(" y ") {
        when (it) {
            "camera" -> "la cámara"
            "microphone" -> "el micrófono"
            else -> "tu ubicación"
        }
    }
    AlertDialog(
        onDismissRequest = { onAnswer(false) },
        title = { Text("¿Permitir que ${ask.origin} use $what?") },
        text = {
            Text(
                if (ask.private) "Espacio privado: el permiso solo vale para esta vez y no se guarda."
                else "Solo para esta petición. La página volverá a preguntar la próxima vez.",
                color = Sl.inkSoft,
            )
        },
        confirmButton = { TextButton(onClick = { onAnswer(true) }) { Text("Permitir") } },
        dismissButton = { TextButton(onClick = { onAnswer(false) }) { Text("Bloquear", color = Sl.danger) } },
    )
}
