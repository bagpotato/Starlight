package io.github.bagpotato.starlight.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Right-swipe action of a row (save, pin, share...). */
class SwipeStart(val label: String, val icon: ImageVector, val onSwipe: () -> Unit)

/**
 * Row with the plan's swipe map: swipe left reveals Share / Delete and a long
 * swipe deletes directly; swipe right runs [start]. Only horizontal drags are
 * taken, so the list keeps scrolling vertically. The same actions are exposed
 * to TalkBack as custom actions.
 */
@Composable
fun SwipeRow(
    onDelete: () -> Unit,
    onShare: (() -> Unit)?,
    start: SwipeStart?,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val offset = remember { Animatable(0f) }
    val density = LocalDensity.current
    val revealPx = with(density) { (if (onShare != null) 152.dp else 80.dp).toPx() }
    val startPx = with(density) { 96.dp.toPx() }

    BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .semantics {
                customActions = buildList {
                    add(CustomAccessibilityAction("Eliminar") { onDelete(); true })
                    onShare?.let { add(CustomAccessibilityAction("Compartir") { it(); true }) }
                    start?.let { add(CustomAccessibilityAction(it.label) { it.onSwipe(); true }) }
                }
            },
    ) {
        val width = constraints.maxWidth.toFloat()
        // Background actions.
        Row(Modifier.matchParentSize()) {
            if (offset.value > 0f && start != null) {
                Row(
                    Modifier.fillMaxHeight().weight(1f).background(Sl.accent).padding(start = 20.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(start.icon, null, tint = Color.White)
                    Text("  ${start.label}", color = Color.White, fontSize = 13.sp)
                }
            } else {
                Box(Modifier.weight(1f))
                if (onShare != null) {
                    ActionCell(Icons.Rounded.Share, "Compartir", Sl.accent) {
                        scope.launch { offset.animateTo(0f) }; onShare()
                    }
                }
                ActionCell(Icons.Rounded.Delete, "Eliminar", Sl.danger) { onDelete() }
            }
        }
        Box(
            Modifier
                .offset { IntOffset(offset.value.roundToInt(), 0) }
                .fillMaxWidth()
                .background(Sl.canvasSubtle)
                .pointerInput(start, onShare) {
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            scope.launch {
                                val x = offset.value
                                when {
                                    x < -width * 0.55f -> { offset.animateTo(-width); onDelete(); offset.snapTo(0f) }
                                    x < -revealPx / 2 -> offset.animateTo(-revealPx, spring())
                                    x > startPx && start != null -> { start.onSwipe(); offset.animateTo(0f, spring()) }
                                    else -> offset.animateTo(0f, spring())
                                }
                            }
                        },
                        onDragCancel = { scope.launch { offset.animateTo(0f) } },
                    ) { change, dx ->
                        change.consume()
                        scope.launch {
                            val max = if (start != null) width * 0.4f else 0f
                            offset.snapTo((offset.value + dx).coerceIn(-width, max))
                        }
                    }
                },
        ) { content() }
    }
}

@Composable
private fun ActionCell(icon: ImageVector, label: String, color: Color, onClick: () -> Unit) {
    Column(
        Modifier.fillMaxHeight().width(76.dp).background(color).clickable(onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = androidx.compose.foundation.layout.Arrangement.Center,
    ) {
        Icon(icon, label, tint = Color.White, modifier = Modifier.size(20.dp))
        Text(label, color = Color.White, fontSize = 11.sp)
    }
}
