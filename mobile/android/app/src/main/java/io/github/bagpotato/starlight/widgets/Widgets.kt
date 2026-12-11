package io.github.bagpotato.starlight.widgets

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CheckBox
import androidx.compose.material.icons.rounded.CheckBoxOutlineBlank
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.CardSize
import io.github.bagpotato.starlight.data.WidgetType
import io.github.bagpotato.starlight.data.newId
import io.github.bagpotato.starlight.ui.Onest
import io.github.bagpotato.starlight.ui.Sl
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.roundToInt

private val ES = Locale.forLanguageTag("es-ES")

/** Body of a widget tile; [onUpdate] receives the new instance settings JSON. */
@Composable
fun WidgetBody(
    card: Card,
    repo: WidgetRepository,
    interactive: Boolean,
    onUpdate: (String) -> Unit,
    onOpenUrl: (String) -> Unit,
) {
    LaunchedEffect(card.widget, card.widgetData) { repo.ensure(card) }
    Box(Modifier.fillMaxSize().padding(14.dp)) {
        when (card.widget) {
            WidgetType.CLOCK -> ClockWidget(card.size)
            WidgetType.WEATHER -> WeatherWidget(card, repo.weatherFor(card))
            WidgetType.TASKS -> TasksWidget(card, interactive, onUpdate)
            WidgetType.NOTES -> NotesWidget(card, interactive, onUpdate)
            WidgetType.RSS -> RssWidget(card, repo.feedFor(card), interactive, onOpenUrl)
            null -> Unit
        }
    }
}

@Composable
private fun ClockWidget(size: CardSize) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            now = System.currentTimeMillis()
            delay(1000 - now % 1000)
        }
    }
    val date = Date(now)
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center) {
        Text(
            SimpleDateFormat("HH:mm", ES).format(date),
            color = Sl.ink, fontFamily = Onest, fontWeight = FontWeight.SemiBold,
            fontSize = if (size == CardSize.S1x1) 38.sp else 52.sp,
        )
        Text(
            SimpleDateFormat(if (size == CardSize.S1x1) "EEE d MMM" else "EEEE, d 'de' MMMM", ES).format(date)
                .replaceFirstChar { it.titlecase(ES) },
            color = Sl.inkSoft, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun WeatherWidget(card: Card, state: Remote<Weather>?) {
    val data = remember(card.widgetData) { runCatching { JSONObject(card.widgetData) }.getOrDefault(JSONObject()) }
    val unit = if (data.optString("units") == "F") "°F" else "°"
    when (state) {
        null, Remote.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp, color = Sl.accent)
        }
        is Remote.Failed -> Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center) {
            Text("🌡️", fontSize = 26.sp)
            Text(state.message, color = Sl.inkSoft, fontSize = 12.sp)
        }
        is Remote.Ready -> {
            val w = state.value
            val (desc, emoji) = weatherLabel(w.code)
            Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.SpaceBetween) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(emoji, fontSize = 28.sp)
                    Spacer(Modifier.width(8.dp))
                    Text("${w.temperature.roundToInt()}$unit", color = Sl.ink, fontSize = 34.sp, fontWeight = FontWeight.SemiBold)
                }
                if (card.size != CardSize.S1x1) {
                    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        w.days.forEach { d ->
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                val day = runCatching { SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).parse(d.date) }.getOrNull()
                                Text(day?.let { SimpleDateFormat("EEE", ES).format(it) } ?: "", color = Sl.inkSoft, fontSize = 11.sp)
                                Text(weatherLabel(d.code).second, fontSize = 16.sp)
                                Text("${d.max.roundToInt()}° ${d.min.roundToInt()}°", color = Sl.ink, fontSize = 11.sp)
                            }
                        }
                    }
                }
                Column {
                    Text(desc, color = Sl.ink, fontSize = 13.sp, maxLines = 1)
                    Text(
                        "${data.optString("city", "Madrid")} · ${SimpleDateFormat("HH:mm", ES).format(Date(state.at))}",
                        color = Sl.inkSoft, fontSize = 11.sp, maxLines = 1,
                    )
                }
            }
        }
    }
}

private data class Task(val id: String, val text: String, val done: Boolean)

private fun readTasks(json: String): List<Task> = runCatching {
    val arr = JSONObject(json).optJSONArray("items") ?: JSONArray()
    (0 until arr.length()).mapNotNull { i ->
        arr.optJSONObject(i)?.let { Task(it.optString("id", newId()), it.optString("text"), it.optBoolean("done")) }
    }
}.getOrDefault(emptyList())

private fun writeTasks(json: String, tasks: List<Task>): String {
    val o = runCatching { JSONObject(json) }.getOrDefault(JSONObject())
    o.put("items", JSONArray(tasks.map { JSONObject().put("id", it.id).put("text", it.text).put("done", it.done) }))
    return o.toString()
}

@Composable
private fun TasksWidget(card: Card, interactive: Boolean, onUpdate: (String) -> Unit) {
    val tasks = remember(card.widgetData) { readTasks(card.widgetData) }
    var draft by remember { mutableStateOf("") }
    Column(Modifier.fillMaxSize()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(card.title.ifBlank { "Tareas" }, color = Sl.ink, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, modifier = Modifier.weight(1f), maxLines = 1)
            Text("${tasks.count { it.done }}/${tasks.size}", color = Sl.accentInk, fontSize = 12.sp)
        }
        Spacer(Modifier.height(6.dp))
        LazyColumn(Modifier.weight(1f), userScrollEnabled = interactive) {
            items(tasks, key = { it.id }) { t ->
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                        .clickable(enabled = interactive) {
                            onUpdate(writeTasks(card.widgetData, tasks.map { if (it.id == t.id) it.copy(done = !it.done) else it }))
                        }
                        .padding(vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        if (t.done) Icons.Rounded.CheckBox else Icons.Rounded.CheckBoxOutlineBlank, null,
                        tint = if (t.done) Sl.success else Sl.inkSoft, modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        t.text, color = if (t.done) Sl.inkSoft else Sl.ink, fontSize = 13.sp, maxLines = 2,
                        textDecoration = if (t.done) TextDecoration.LineThrough else null,
                    )
                }
            }
        }
        if (card.size == CardSize.S2x2 && interactive) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 4.dp)) {
                Icon(Icons.Rounded.Add, null, tint = Sl.accentInk, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                val add = {
                    if (draft.isNotBlank()) {
                        onUpdate(writeTasks(card.widgetData, tasks + Task(newId(), draft.trim().take(200), false)))
                        draft = ""
                    }
                }
                Box(Modifier.weight(1f)) {
                    if (draft.isEmpty()) Text("Nueva tarea", color = Sl.inkSoft, fontSize = 13.sp)
                    BasicTextField(
                        value = draft, onValueChange = { draft = it }, singleLine = true,
                        textStyle = TextStyle(color = Sl.ink, fontSize = 13.sp, fontFamily = Onest),
                        cursorBrush = SolidColor(Sl.accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { add() }),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}

@Composable
private fun NotesWidget(card: Card, interactive: Boolean, onUpdate: (String) -> Unit) {
    val stored = remember(card.id) { runCatching { JSONObject(card.widgetData).optString("text") }.getOrDefault("") }
    var text by remember(card.id) { mutableStateOf(stored) }
    // Debounced save so typing does not rewrite the store on every key.
    LaunchedEffect(text) {
        delay(500)
        val o = runCatching { JSONObject(card.widgetData) }.getOrDefault(JSONObject())
        if (o.optString("text") != text) onUpdate(o.put("text", text.take(20_000)).toString())
    }
    Column(Modifier.fillMaxSize()) {
        Text(card.title.ifBlank { "Notas" }, color = Sl.ink, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
        Spacer(Modifier.height(6.dp))
        Box(Modifier.weight(1f).fillMaxWidth()) {
            if (text.isEmpty()) Text("Escribe una idea…", color = Sl.inkSoft, fontSize = 13.sp)
            BasicTextField(
                value = text, onValueChange = { text = it }, enabled = interactive,
                textStyle = TextStyle(color = Sl.ink, fontSize = 13.sp, fontFamily = Onest, lineHeight = 18.sp),
                cursorBrush = SolidColor(Sl.accent),
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

@Composable
private fun RssWidget(card: Card, state: Remote<List<Headline>>?, interactive: Boolean, onOpenUrl: (String) -> Unit) {
    val feed = remember(card.widgetData) { runCatching { JSONObject(card.widgetData).optString("feed") }.getOrDefault("") }
    val name = RSS_FEEDS.firstOrNull { it.first == feed }?.second ?: "RSS"
    Column(Modifier.fillMaxSize()) {
        Text(name, color = Sl.accentInk, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
        Spacer(Modifier.height(4.dp))
        when (state) {
            null, Remote.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp, color = Sl.accent)
            }
            is Remote.Failed -> Text(state.message, color = Sl.inkSoft, fontSize = 12.sp)
            is Remote.Ready -> LazyColumn(userScrollEnabled = interactive) {
                items(state.value.take(if (card.size == CardSize.S1x1) 3 else 30), key = { it.link }) { h ->
                    Text(
                        h.title, color = Sl.ink, fontSize = 13.sp, maxLines = 2, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(6.dp))
                            .clickable(enabled = interactive) { onOpenUrl(h.link) }
                            .padding(vertical = 5.dp),
                    )
                }
            }
        }
    }
}

/** Per-widget settings (city for weather, feed for RSS). */
@Composable
fun WidgetSettingsDialog(card: Card, repo: WidgetRepository, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    val data = remember(card.widgetData) { runCatching { JSONObject(card.widgetData) }.getOrDefault(JSONObject()) }
    val scope = rememberCoroutineScope()
    var city by remember { mutableStateOf(data.optString("city", "Madrid")) }
    var fahrenheit by remember { mutableStateOf(data.optString("units") == "F") }
    var feed by remember { mutableStateOf(data.optString("feed", RSS_FEEDS.first().first)) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Configurar ${card.widget?.label ?: "widget"}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                when (card.widget) {
                    WidgetType.WEATHER -> {
                        OutlinedTextField(city, { city = it.take(64); error = null }, label = { Text("Ciudad") }, singleLine = true, isError = error != null)
                        error?.let { Text(it, color = Sl.danger, fontSize = 12.sp) }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilterChip(!fahrenheit, { fahrenheit = false }, label = { Text("°C") })
                            FilterChip(fahrenheit, { fahrenheit = true }, label = { Text("°F") })
                        }
                    }
                    WidgetType.RSS -> RSS_FEEDS.forEach { (url, label) ->
                        FilterChip(feed == url, { feed = url }, label = { Text(label) })
                    }
                    else -> Text("Este widget no tiene ajustes.", color = Sl.inkSoft)
                }
            }
        },
        confirmButton = {
            TextButton(enabled = !busy, onClick = {
                when (card.widget) {
                    WidgetType.WEATHER -> {
                        busy = true
                        scope.launch {
                            val geo = runCatching { repo.geocode(city) }.getOrNull()
                            busy = false
                            if (geo == null) { error = "No encuentro esa ciudad"; return@launch }
                            data.put("city", geo.first).put("latitude", geo.second).put("longitude", geo.third).put("units", if (fahrenheit) "F" else "C")
                            onSave(data.toString())
                        }
                    }
                    WidgetType.RSS -> onSave(data.put("feed", feed).toString())
                    else -> onDismiss()
                }
            }) { Text(if (busy) "Buscando…" else "Guardar") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancelar") } },
    )
}
