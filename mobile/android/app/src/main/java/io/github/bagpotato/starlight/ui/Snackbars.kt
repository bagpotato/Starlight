package io.github.bagpotato.starlight.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.abs
import kotlin.math.roundToInt

class SnackbarItem(
    val message: String,
    val actionLabel: String? = null,
    val onAction: (() -> Unit)? = null,
    val durationMs: Long = 5000,
    /** Runs when the snackbar goes away without its action (e.g. finalize a delete). */
    val onTimeout: (() -> Unit)? = null,
)

/** One snackbar at a time, first in first out; never a stack over the content. */
class SnackbarController {
    private val queue = ArrayDeque<SnackbarItem>()
    var current by mutableStateOf<SnackbarItem?>(null)
        private set

    fun show(item: SnackbarItem) {
        if (current == null) current = item else queue.addLast(item)
    }

    fun show(message: String, actionLabel: String? = null, onTimeout: (() -> Unit)? = null, onAction: (() -> Unit)? = null) =
        show(SnackbarItem(message, actionLabel, onAction, onTimeout = onTimeout))

    fun dismiss(actioned: Boolean = false) {
        val c = current ?: return
        if (actioned) c.onAction?.invoke() else c.onTimeout?.invoke()
        current = queue.removeFirstOrNull()
    }
}

@Composable
fun SnackbarRegion(controller: SnackbarController, modifier: Modifier = Modifier) {
    Box(modifier.semantics { paneTitle = "Notificaciones" }) {
        AnimatedContent(
            targetState = controller.current,
            transitionSpec = {
                (slideInVertically { it } + fadeIn()).togetherWith(slideOutVertically { it } + fadeOut())
            },
            label = "snackbar",
        ) { item ->
            if (item != null) SnackbarView(item, controller)
        }
    }
}

@Composable
private fun SnackbarView(item: SnackbarItem, controller: SnackbarController) {
    var paused by remember(item) { mutableStateOf(false) }
    var dx by remember(item) { mutableFloatStateOf(0f) }
    var dy by remember(item) { mutableFloatStateOf(0f) }

    // Pauses while pressed; resumes with the full time left, so reading is never cut short.
    LaunchedEffect(item, paused) {
        if (!paused) {
            delay(item.durationMs)
            if (controller.current === item) controller.dismiss()
        }
    }

    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .offset { IntOffset(dx.roundToInt(), dy.coerceAtLeast(0f).roundToInt()) }
            .graphicsLayer { alpha = 1f - (abs(dx) / 600f).coerceIn(0f, 0.8f) }
            .heightIn(min = 52.dp)
            .glass(RoundedCornerShape(18.dp), fill = Sl.glassStrong, elevation = 8.dp)
            .pointerInput(item) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    paused = true
                    waitForUpOrCancellation()
                    paused = false
                }
            }
            .pointerInput(item) {
                detectDragGestures(
                    onDragEnd = {
                        if (abs(dx) > 160f || dy > 80f) controller.dismiss() else { dx = 0f; dy = 0f }
                    },
                    onDragCancel = { dx = 0f; dy = 0f },
                ) { _, drag -> dx += drag.x; dy += drag.y }
            }
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(item.message, color = Sl.ink, fontSize = 14.sp, modifier = Modifier.weight(1f).padding(vertical = 12.dp))
        if (item.actionLabel != null) {
            TextButton(onClick = { controller.dismiss(actioned = true) }) {
                Text(item.actionLabel, color = Sl.accentInk, fontSize = 14.sp)
            }
        }
        Spacer(Modifier.width(2.dp))
        IconButton(onClick = { controller.dismiss() }, modifier = Modifier.size(40.dp)) {
            Icon(Icons.Rounded.Close, "Cerrar notificación", tint = Sl.inkSoft, modifier = Modifier.size(18.dp))
        }
    }
}
