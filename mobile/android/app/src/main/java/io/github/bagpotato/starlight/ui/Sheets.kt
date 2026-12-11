package io.github.bagpotato.starlight.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material.icons.automirrored.rounded.DriveFileMove
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.AspectRatio
import androidx.compose.material.icons.rounded.Backup
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.DesktopWindows
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.FolderOff
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Upload
import androidx.compose.material.icons.rounded.Widgets
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bagpotato.starlight.AppActions
import io.github.bagpotato.starlight.BuildConfig
import io.github.bagpotato.starlight.LibraryTab
import io.github.bagpotato.starlight.Sheet
import io.github.bagpotato.starlight.StarlightViewModel
import io.github.bagpotato.starlight.Tab
import io.github.bagpotato.starlight.data.ACCENTS
import io.github.bagpotato.starlight.data.AiProvider
import io.github.bagpotato.starlight.data.AppState
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.CardKind
import io.github.bagpotato.starlight.data.CardSize
import io.github.bagpotato.starlight.data.Space
import io.github.bagpotato.starlight.data.ThemeMode
import io.github.bagpotato.starlight.data.WidgetType
import io.github.bagpotato.starlight.web.SEARCH_ENGINES
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.displayHost
import io.github.bagpotato.starlight.widgets.WidgetSettingsDialog

/** Renders whichever sheet or dialog [StarlightViewModel.sheet] names. */
@Composable
fun Sheets(state: AppState, vm: StarlightViewModel, engine: WebEngine, actions: AppActions) {
    val close = { vm.sheet = null }
    when (val s = vm.sheet) {
        null -> Unit
        Sheet.Menu -> MenuSheet(state, vm, engine, actions, close)
        Sheet.SpaceSelector -> SpaceSelectorSheet(state, vm, close)
        Sheet.AddToSpace -> AddToSpaceSheet(state, vm, close)
        is Sheet.CardMenu -> state.findCard(s.cardId)?.let { (space, card) -> CardMenuSheet(card, space, state, vm, actions, close) } ?: close()
        Sheet.Settings -> SettingsSheet(state, vm, engine, actions, close)
        is Sheet.Group -> state.findCard(s.groupId)?.let { (space, card) -> GroupSheet(card, space, vm, engine, close) } ?: close()
        is Sheet.NewSpace -> SpaceDialog(null, s.private, canDelete = false, onDismiss = close, onSave = { name, accent, private ->
            vm.store.addSpace(name, accent, private); vm.selectTab(Tab.SPACES); close()
        }, onDelete = {})
        is Sheet.EditSpace -> state.spaces.firstOrNull { it.id == s.spaceId }?.let { space ->
            SpaceDialog(space, space.private, canDelete = state.spaces.size > 1, onDismiss = close,
                onSave = { name, accent, _ -> vm.store.updateSpace(space.id, name, accent); close() },
                onDelete = { vm.store.removeSpace(space.id).forEach { engine.close(it); engine.forget(it) }; close() })
        } ?: close()
        is Sheet.WidgetSettings -> state.findCard(s.cardId)?.let { (_, card) ->
            WidgetSettingsDialog(card, vm.widgets, onDismiss = close, onSave = { vm.updateWidget(card, it); close() })
        } ?: close()
        is Sheet.RenameCard -> state.findCard(s.cardId)?.let { (_, card) -> RenameDialog(card, vm, close) } ?: close()
        is Sheet.MoveCard -> state.findCard(s.cardId)?.let { (space, card) -> MoveSheet(card, space, state, vm, close) } ?: close()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun StarSheet(onDismiss: () -> Unit, title: String, skipHalf: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = skipHalf),
        containerColor = Sl.canvasSubtle,
    ) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, color = Sl.ink, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            IconButton(onClick = onDismiss) { Icon(Icons.Rounded.Close, "Cerrar", tint = Sl.inkSoft) }
        }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 28.dp), content = content)
    }
}

// --- 1. Menú principal -----------------------------------------------------

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MenuSheet(state: AppState, vm: StarlightViewModel, engine: WebEngine, actions: AppActions, close: () -> Unit) {
    val focused = vm.focusedCardId?.let(state::findCard)?.second
    val tab = focused?.let { engine.tab(it.id) }
    val pageUrl = tab?.url?.ifBlank { focused.url } ?: focused?.url
    StarSheet(close, if (focused != null) displayHost(focused.url) else "Menú") {
        if (focused != null && tab != null && pageUrl != null) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Atrás") { engine.peek(focused.id)?.goBack(); close() }
                CircleButton(Icons.AutoMirrored.Rounded.ArrowForward, "Adelante") { engine.peek(focused.id)?.goForward(); close() }
                CircleButton(Icons.Rounded.Refresh, "Recargar") { engine.peek(focused.id)?.reload(); close() }
                val marked = state.isBookmarked(pageUrl)
                CircleButton(if (marked) Icons.Rounded.Star else Icons.Rounded.StarBorder, if (marked) "Quitar marcador" else "Añadir marcador", active = marked) {
                    vm.store.toggleBookmark(pageUrl, tab.title.ifBlank { focused.title })
                }
            }
            Spacer(Modifier.height(14.dp))
        }
        // Adblocker card.
        Row(
            Modifier.fillMaxWidth().glass(RoundedCornerShape(18.dp), fill = Sl.card).padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Rounded.Shield, null, tint = if (state.settings.adblock) Sl.success else Sl.inkSoft)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text("Bloqueador", color = Sl.ink, fontWeight = FontWeight.SemiBold)
                Text(
                    if (state.settings.adblock) "${engine.blockedTotal} bloqueados en esta sesión" + (tab?.let { " · ${it.blocked} en esta página" } ?: "")
                    else "Desactivado",
                    color = Sl.inkSoft, fontSize = 12.sp,
                )
            }
            Switch(state.settings.adblock, { v -> vm.store.updateSettings { it.copy(adblock = v) } })
        }
        Spacer(Modifier.height(12.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp), maxItemsInEachRow = 3) {
            val mod = Modifier.weight(1f)
            MenuTile(Icons.Rounded.Lock, "Nuevo espacio privado", mod, tint = Sl.private) { vm.sheet = Sheet.NewSpace(private = true) }
            MenuTile(Icons.Rounded.Edit, if (vm.editMode) "Salir de edición" else "Modo edición", mod) {
                vm.closeFocus(); vm.selectTab(Tab.SPACES); vm.editMode = !vm.editMode; close()
            }
            MenuTile(Icons.Rounded.Download, "Descargas", mod) { vm.selectTab(Tab.LIBRARY); vm.libraryTab = LibraryTab.DOWNLOADS; close() }
            val desktop = focused?.desktopMode ?: state.settings.desktopByDefault
            MenuTile(Icons.Rounded.DesktopWindows, if (focused != null) (if (desktop) "Vista móvil" else "Modo escritorio") else "Escritorio por defecto", mod, active = desktop) {
                if (focused != null) {
                    vm.store.setDesktopMode(focused.id, !focused.desktopMode)
                    engine.setDesktopMode(focused.id, !focused.desktopMode)
                } else vm.store.updateSettings { it.copy(desktopByDefault = !it.desktopByDefault) }
                close()
            }
            MenuTile(Icons.Rounded.Share, "Compartir", mod) {
                if (focused != null && pageUrl != null) actions.share(pageUrl, focused.title)
                else actions.share("https://github.com/bagpotato/Starlight", "Starlight")
                close()
            }
            MenuTile(Icons.Rounded.Settings, "Ajustes", mod) { vm.sheet = Sheet.Settings }
        }
        Spacer(Modifier.height(16.dp))
        SectionLabel("Copia de seguridad")
        Text("Compatible con Starlight para escritorio: espacios, tarjetas y widgets. Nunca historial ni cookies; los espacios privados no se exportan.", color = Sl.inkSoft, fontSize = 12.sp)
        Row(Modifier.padding(top = 6.dp)) {
            TextButton(onClick = { actions.exportBackup(); close() }) {
                Icon(Icons.Rounded.Upload, null); Text("  Exportar")
            }
            TextButton(onClick = { actions.importBackup(); close() }) {
                Icon(Icons.Rounded.Backup, null); Text("  Importar")
            }
        }
    }
}

@Composable
private fun MenuTile(icon: ImageVector, label: String, modifier: Modifier, tint: Color = Sl.accentInk, active: Boolean = false, onClick: () -> Unit) {
    Column(
        modifier.height(92.dp).glass(RoundedCornerShape(18.dp), fill = if (active) Sl.accentSoft else Sl.card).clickable(onClick = onClick).padding(10.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Icon(icon, null, tint = tint)
        Text(label, color = Sl.ink, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

// --- 2. Selector de espacios ------------------------------------------------

@Composable
private fun SpaceSelectorSheet(state: AppState, vm: StarlightViewModel, close: () -> Unit) {
    StarSheet(close, "Espacios") {
        state.spaces.forEach { space ->
            val active = space.id == state.activeSpaceId
            val color = if (space.private) Sl.private else space.accent.toColor()
            Row(
                Modifier.fillMaxWidth().padding(vertical = 4.dp)
                    .glass(RoundedCornerShape(18.dp), fill = if (active) color.copy(alpha = 0.16f) else Sl.card)
                    .clickable { vm.store.setActiveSpace(space.id); close() }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(34.dp).clip(CircleShape).background(color), contentAlignment = Alignment.Center) {
                    if (space.private) Icon(Icons.Rounded.Lock, null, tint = Color.White, modifier = Modifier.size(16.dp))
                    else Text(space.name.take(1).uppercase(), color = Color.White, fontWeight = FontWeight.Bold)
                }
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(space.name, color = Sl.ink, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
                        if (space.private) Text(
                            "  InPrivate", color = Sl.private, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
                        )
                    }
                    val n = space.cards.size
                    Text("$n ${if (n == 1) "tarjeta" else "tarjetas"}", color = Sl.inkSoft, fontSize = 12.sp)
                }
                if (active) Icon(Icons.Rounded.Check, "Activo", tint = color)
                IconButton(onClick = { vm.sheet = Sheet.EditSpace(space.id) }) { Icon(Icons.Rounded.Edit, "Editar ${space.name}", tint = Sl.inkSoft) }
            }
        }
        Row(Modifier.padding(top = 8.dp)) {
            TextButton(onClick = { vm.sheet = Sheet.NewSpace(private = false) }) { Text("+ Nuevo espacio") }
            TextButton(onClick = { vm.sheet = Sheet.NewSpace(private = true) }) { Text("+ Espacio privado", color = Sl.private) }
        }
    }
}

// --- 3. Añadir al espacio ---------------------------------------------------

private val WIDGET_DESCRIPTIONS = mapOf(
    WidgetType.CLOCK to "Hora y fecha en tiempo real",
    WidgetType.WEATHER to "Tiempo actual y previsión (Open-Meteo)",
    WidgetType.TASKS to "Lista de pendientes",
    WidgetType.NOTES to "Bloc para ideas y borradores",
    WidgetType.RSS to "Titulares de una fuente RSS",
)

@Composable
private fun AddToSpaceSheet(state: AppState, vm: StarlightViewModel, close: () -> Unit) {
    var page by remember { mutableStateOf(0) }
    var url by remember { mutableStateOf("") }
    var size by remember { mutableStateOf(CardSize.S1x1) }
    var group by remember { mutableStateOf("") }
    val space = state.activeSpace
    StarSheet(close, "Añadir a «${space.name}»") {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("Nueva web", "Widgets", "Nuevo grupo").forEachIndexed { i, label ->
                FilterChip(page == i, { page = i }, label = { Text(label) },
                    colors = FilterChipDefaults.filterChipColors(selectedContainerColor = Sl.accentSoft, selectedLabelColor = Sl.accentInk))
            }
        }
        Spacer(Modifier.height(14.dp))
        when (page) {
            0 -> {
                OutlinedTextField(
                    url, { url = it }, singleLine = true, label = { Text("URL o búsqueda") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go, autoCorrectEnabled = false),
                    keyboardActions = KeyboardActions(onGo = { if (url.isNotBlank()) { close(); vm.openInputSized(url, size) } }),
                    modifier = Modifier.fillMaxWidth().imePadding(),
                )
                Spacer(Modifier.height(10.dp))
                Text("Tamaño", color = Sl.inkSoft, fontSize = 13.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    CardSize.entries.forEach { s -> FilterChip(size == s, { size = s }, label = { Text(s.label) }) }
                }
                Spacer(Modifier.height(8.dp))
                TextButton(enabled = url.isNotBlank(), onClick = { close(); vm.openInputSized(url, size) }) { Text("Abrir como tarjeta") }
            }
            1 -> WidgetType.entries.forEach { type ->
                Row(
                    Modifier.fillMaxWidth().padding(vertical = 4.dp).glass(RoundedCornerShape(16.dp), fill = Sl.card)
                        .clickable {
                            vm.store.addWidget(space.id, type)
                            vm.snackbars.show("${type.label} añadido")
                            close()
                        }
                        .padding(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Widgets, null, tint = Sl.accentInk)
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(type.label, color = Sl.ink, fontWeight = FontWeight.SemiBold)
                        Text(WIDGET_DESCRIPTIONS[type].orEmpty(), color = Sl.inkSoft, fontSize = 12.sp)
                    }
                    Text(type.defaultSize.label, color = Sl.inkSoft, fontSize = 12.sp)
                }
            }
            else -> {
                OutlinedTextField(group, { group = it.take(40) }, singleLine = true, label = { Text("Nombre del grupo") }, modifier = Modifier.fillMaxWidth())
                Text("Después, mueve tarjetas al grupo desde su menú (mantén pulsada una tarjeta).", color = Sl.inkSoft, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))
                TextButton(onClick = {
                    vm.store.addGroup(space.id, group)
                    vm.snackbars.show("Grupo creado")
                    close()
                }) { Text("Crear grupo") }
            }
        }
    }
}

// --- 4. Menú contextual de tarjeta -----------------------------------------

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CardMenuSheet(card: Card, space: Space, state: AppState, vm: StarlightViewModel, actions: AppActions, close: () -> Unit) {
    val title = when (card.kind) {
        CardKind.WEB -> card.title.ifBlank { displayHost(card.url) }
        CardKind.WIDGET -> card.widget?.label ?: "Widget"
        CardKind.GROUP -> card.title
    }
    StarSheet(close, title, skipHalf = true) {
        if (card.isWeb) MenuRow(Icons.Rounded.Fullscreen, "Pantalla completa") { close(); vm.focus(card.id) }
        if (card.isGroup) MenuRow(Icons.Rounded.Folder, "Abrir grupo") { vm.sheet = Sheet.Group(card.id) }
        MenuRow(Icons.Rounded.PushPin, if (card.pinned) "Desfijar" else "Fijar arriba") { vm.togglePin(card); close() }
        Text("Tamaño", color = Sl.inkSoft, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CardSize.entries.forEach { s ->
                FilterChip(card.size == s, { vm.store.setCardSize(card.id, s) }, label = { Text(s.label) }, leadingIcon = { Icon(Icons.Rounded.AspectRatio, null, Modifier.size(16.dp)) })
            }
        }
        HorizontalDivider(color = Sl.border, modifier = Modifier.padding(vertical = 8.dp))
        MenuRow(Icons.AutoMirrored.Rounded.DriveFileMove, "Mover de espacio o a un grupo…") { vm.sheet = Sheet.MoveCard(card.id) }
        if (card.groupId != null) MenuRow(Icons.Rounded.FolderOff, "Sacar del grupo") { vm.store.setGroup(card.id, null); close() }
        MenuRow(Icons.Rounded.Edit, if (card.isWeb) "Renombrar y etiqueta" else "Renombrar") { vm.sheet = Sheet.RenameCard(card.id) }
        if (card.widget == WidgetType.WEATHER || card.widget == WidgetType.RSS) {
            MenuRow(Icons.Rounded.Tune, "Configurar widget") { vm.sheet = Sheet.WidgetSettings(card.id) }
        }
        if (card.isWeb) {
            val marked = state.isBookmarked(card.url)
            MenuRow(if (marked) Icons.Rounded.Star else Icons.Rounded.StarBorder, if (marked) "Quitar marcador" else "Añadir marcador") {
                vm.store.toggleBookmark(card.url, card.title); close()
            }
            MenuRow(Icons.Rounded.Share, "Compartir") { actions.share(card.url, card.title); close() }
            MenuRow(Icons.Rounded.ContentCopy, "Copiar enlace") { actions.copy(card.url); close() }
            MenuRow(Icons.AutoMirrored.Rounded.OpenInNew, "Abrir en otra app") { actions.openInOtherApp(card.url); close() }
        }
        MenuRow(Icons.Rounded.Edit, "Modo edición") { vm.editMode = true; vm.tab = Tab.SPACES; close() }
        MenuRow(Icons.Rounded.Close, if (card.isGroup) "Eliminar grupo" else "Cerrar tarjeta", danger = true) { close(); vm.closeCard(card.id) }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, danger: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(enabled = enabled, onClick = onClick).padding(vertical = 13.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = when { !enabled -> Sl.inkSoft.copy(alpha = 0.5f); danger -> Sl.danger; else -> Sl.ink }
        Icon(icon, null, tint = if (danger) Sl.danger else if (enabled) Sl.inkSoft else c)
        Spacer(Modifier.width(16.dp))
        Text(label, color = c, fontSize = 15.sp)
    }
}

/** Move to another space (public ↔ private crossing blocked) or into a group of this space. */
@Composable
private fun MoveSheet(card: Card, space: Space, state: AppState, vm: StarlightViewModel, close: () -> Unit) {
    StarSheet(close, "Mover") {
        SectionLabel("A otro espacio")
        state.spaces.filter { it.id != space.id }.forEach { target ->
            val blocked = target.private != space.private
            MenuRow(
                if (target.private) Icons.Rounded.Lock else Icons.Rounded.Language,
                target.name + if (blocked) (if (target.private) " · no se puede (privado)" else " · no se puede (público)") else "",
                enabled = !blocked,
            ) { vm.moveCard(card, target.id); close() }
        }
        if (!card.isGroup) {
            val groups = space.cards.filter { it.isGroup && it.id != card.groupId }
            if (groups.isNotEmpty()) {
                SectionLabel("A un grupo")
                groups.forEach { g ->
                    MenuRow(Icons.Rounded.Folder, g.title) {
                        vm.store.setGroup(card.id, g.id)
                        vm.snackbars.show("Movida a «${g.title}»", "Deshacer") { vm.store.setGroup(card.id, card.groupId) }
                        close()
                    }
                }
            }
        }
        if (space.private) Text("Las tarjetas privadas no pueden salir de los espacios privados, y al revés.", color = Sl.inkSoft, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))
    }
}

@Composable
private fun GroupSheet(group: Card, space: Space, vm: StarlightViewModel, engine: WebEngine, close: () -> Unit) {
    val children = space.children(group.id)
    StarSheet(close, group.title) {
        if (children.isEmpty()) EmptyNote("Este grupo está vacío. Mantén pulsada una tarjeta y elige «Mover… a un grupo».")
        children.forEach { c ->
            val host = displayHost(c.url)
            Row(
                Modifier.fillMaxWidth().padding(vertical = 3.dp).glass(RoundedCornerShape(16.dp), fill = Sl.card)
                    .clickable(enabled = c.isWeb) { close(); vm.focus(c.id) }.padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (c.isWeb) Favicon(host, engine.tab(c.id).favicon, 28.dp) else Icon(Icons.Rounded.Widgets, null, tint = Sl.accentInk)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(c.title.ifBlank { c.widget?.label ?: host }, color = Sl.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (c.isWeb) Text(host, color = Sl.inkSoft, fontSize = 12.sp)
                }
                IconButton(onClick = { vm.store.setGroup(c.id, null) }) { Icon(Icons.Rounded.FolderOff, "Sacar del grupo", tint = Sl.inkSoft) }
            }
        }
        TextButton(onClick = { vm.sheet = Sheet.CardMenu(group.id) }) { Text("Opciones del grupo") }
    }
}

// --- 5. Ajustes -------------------------------------------------------------

@Composable
private fun SettingsSheet(state: AppState, vm: StarlightViewModel, engine: WebEngine, actions: AppActions, close: () -> Unit) {
    var confirmWipe by remember { mutableStateOf(false) }
    val s = state.settings
    StarSheet(close, "Ajustes", skipHalf = true) {
        SectionLabel("Tema")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ThemeMode.entries.forEach { m ->
                FilterChip(s.theme == m, { vm.store.updateSettings { it.copy(theme = m) } }, label = { Text(m.label) },
                    colors = FilterChipDefaults.filterChipColors(selectedContainerColor = Sl.accentSoft, selectedLabelColor = Sl.accentInk))
            }
        }
        SwitchRow("Cielo animado", "Estrellas que titilan; se detiene con ahorro de batería o sin animaciones", s.starfield) { v ->
            vm.store.updateSettings { it.copy(starfield = v) }
        }
        SectionLabel("Motor de búsqueda")
        SEARCH_ENGINES.forEach { e ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { vm.store.updateSettings { it.copy(searchEngine = e.id) } },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RadioButton(s.searchEngine == e.id, { vm.store.updateSettings { it.copy(searchEngine = e.id) } })
                Text(e.label, color = Sl.ink)
            }
        }
        SectionLabel("Asistente de IA")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AiProvider.entries.forEach { p ->
                FilterChip(s.aiProvider == p, { vm.store.updateSettings { it.copy(aiProvider = p) } }, label = { Text(p.label) })
            }
        }
        Text("Se abre la web del asistente con tu propia cuenta. Bloqueado en espacios privados.", color = Sl.inkSoft, fontSize = 12.sp)
        SectionLabel("Privacidad")
        SwitchRow("Bloquear anuncios y rastreadores", "Lista integrada de Starlight", s.adblock) { v -> vm.store.updateSettings { it.copy(adblock = v) } }
        SwitchRow(
            "Aislamiento de espacios privados",
            if (engine.privateIsolation) "Perfil web separado que se borra al cerrar" else "Tu WebView no admite perfiles: las cookies se comparten con los espacios normales",
            engine.privateIsolation, enabled = false,
        ) {}
        SwitchRow("Modo escritorio por defecto", "Las tarjetas nuevas piden la versión de escritorio", s.desktopByDefault) { v ->
            vm.store.updateSettings { it.copy(desktopByDefault = v) }
        }
        TextButton(onClick = { confirmWipe = true }) { Text("Borrar cookies, caché y datos de sitios", color = Sl.danger) }
        TextButton(onClick = { vm.store.clearHistory(); vm.snackbars.show("Historial borrado") }) { Text("Borrar historial", color = Sl.danger) }
        SectionLabel("Acerca de")
        Row(verticalAlignment = Alignment.CenterVertically) {
            BrandMark(Modifier.size(36.dp))
            Spacer(Modifier.width(12.dp))
            Column {
                Text("Starlight para Android ${BuildConfig.VERSION_NAME}", color = Sl.ink, fontSize = 14.sp)
                Text("«The grid as a sky» · MIT · Fuente Onest (OFL)", color = Sl.inkSoft, fontSize = 12.sp)
            }
        }
    }
    if (confirmWipe) {
        AlertDialog(
            onDismissRequest = { confirmWipe = false },
            title = { Text("¿Borrar datos de navegación?") },
            text = { Text("Se cerrará la sesión en los sitios web y se vaciará la caché. Tus tarjetas, marcadores e historial se mantienen.") },
            confirmButton = {
                TextButton(onClick = { engine.clearBrowsingData(); confirmWipe = false; vm.snackbars.show("Datos de navegación borrados") }) {
                    Text("Borrar", color = Sl.danger)
                }
            },
            dismissButton = { TextButton(onClick = { confirmWipe = false }) { Text("Cancelar") } },
        )
    }
}

@Composable
private fun SwitchRow(title: String, subtitle: String, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, color = Sl.ink, fontSize = 15.sp)
            Text(subtitle, color = Sl.inkSoft, fontSize = 12.sp)
        }
        Spacer(Modifier.width(12.dp))
        Switch(checked = checked, onCheckedChange = onChange, enabled = enabled)
    }
}

// --- 6. Diálogos ------------------------------------------------------------

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SpaceDialog(
    space: Space?,
    privateInit: Boolean,
    canDelete: Boolean,
    onDismiss: () -> Unit,
    onSave: (name: String, accent: Long, private: Boolean) -> Unit,
    onDelete: () -> Unit,
) {
    var name by remember { mutableStateOf(space?.name.orEmpty()) }
    var accent by remember { mutableStateOf(space?.accent ?: ACCENTS.first()) }
    var private by remember { mutableStateOf(privateInit) }
    var confirmDelete by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (space == null) (if (private) "Nuevo espacio privado" else "Nuevo espacio") else "Editar espacio") },
        text = {
            Column {
                OutlinedTextField(name, { name = it.take(32) }, label = { Text("Nombre") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                if (!private) {
                    Spacer(Modifier.height(14.dp))
                    Text("Acento", color = Sl.inkSoft, fontSize = 13.sp)
                    Spacer(Modifier.height(6.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ACCENTS.forEach { a ->
                            Box(
                                Modifier.size(34.dp).clip(CircleShape).background(a.toColor())
                                    .then(if (a == accent) Modifier.border(3.dp, Sl.ink, CircleShape) else Modifier)
                                    .clickable { accent = a },
                            )
                        }
                    }
                }
                if (space == null) {
                    Spacer(Modifier.height(8.dp))
                    SwitchRow("Privado (InPrivate)", "Sin historial; perfil aislado; las tarjetas se borran al salir", private) { private = it }
                } else if (canDelete) {
                    Spacer(Modifier.height(6.dp))
                    TextButton(onClick = { confirmDelete = true }) { Text("Eliminar espacio", color = Sl.danger) }
                }
            }
        },
        confirmButton = { TextButton(onClick = { onSave(name.trim(), accent, private) }) { Text("Guardar") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancelar") } },
    )

    if (confirmDelete && space != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("¿Eliminar «${space.name}»?") },
            text = {
                Text(
                    if (space.private) "Es un espacio privado: sus ${space.cards.size} tarjetas y su sesión se borran para siempre. No se puede deshacer."
                    else "Se cerrarán sus ${space.cards.size} tarjetas. No se puede deshacer.",
                )
            },
            confirmButton = { TextButton(onClick = { confirmDelete = false; onDelete() }) { Text("Eliminar", color = Sl.danger) } },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancelar") } },
        )
    }
}

@Composable
private fun RenameDialog(card: Card, vm: StarlightViewModel, close: () -> Unit) {
    var title by remember { mutableStateOf(card.title) }
    var pill by remember { mutableStateOf(card.pill) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Renombrar") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(title, { title = it.take(120) }, label = { Text("Título") }, singleLine = true)
                OutlinedTextField(pill, { pill = it.take(24) }, label = { Text("Etiqueta (píldora)") }, singleLine = true)
            }
        },
        confirmButton = { TextButton(onClick = { vm.store.renameCard(card.id, title, pill); close() }) { Text("Guardar") } },
        dismissButton = { TextButton(onClick = close) { Text("Cancelar") } },
    )
}
