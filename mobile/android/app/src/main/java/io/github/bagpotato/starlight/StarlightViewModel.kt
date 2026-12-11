package io.github.bagpotato.starlight

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.bagpotato.starlight.data.Card
import io.github.bagpotato.starlight.data.CardSize
import io.github.bagpotato.starlight.data.DownloadEntry
import io.github.bagpotato.starlight.data.StarlightStore
import io.github.bagpotato.starlight.data.WidgetType
import io.github.bagpotato.starlight.ui.SnackbarController
import io.github.bagpotato.starlight.web.AdBlocker
import io.github.bagpotato.starlight.web.DownloadTracker
import io.github.bagpotato.starlight.web.WebEngine
import io.github.bagpotato.starlight.web.WebPermissionAsk
import io.github.bagpotato.starlight.web.resolveInput
import io.github.bagpotato.starlight.widgets.WidgetRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

enum class Tab(val label: String) { SPACES("Espacios"), EXPLORE("Explorar"), LIBRARY("Biblioteca"), AI("IA") }

enum class LibraryTab(val label: String) { BOOKMARKS("Marcadores"), HISTORY("Historial"), DOWNLOADS("Descargas") }

/** Every bottom sheet / dialog of the app; only one is open at a time. */
sealed interface Sheet {
    data object Menu : Sheet
    data object SpaceSelector : Sheet
    data object AddToSpace : Sheet
    data class CardMenu(val cardId: String) : Sheet
    data object Settings : Sheet
    data class Group(val groupId: String) : Sheet
    data class NewSpace(val private: Boolean) : Sheet
    data class EditSpace(val spaceId: String) : Sheet
    data class WidgetSettings(val cardId: String) : Sheet
    data class RenameCard(val cardId: String) : Sheet
    data class MoveCard(val cardId: String) : Sheet
}

class StarlightViewModel(app: Application) : AndroidViewModel(app) {
    val store = StarlightStore(app, viewModelScope)
    val adBlocker: AdBlocker by lazy { AdBlocker.fromAssets(app) }
    val widgets = WidgetRepository(viewModelScope)
    val downloads = DownloadTracker(app)
    val snackbars = SnackbarController()

    /** Set by the activity; WebViews belong to it, not to the ViewModel. */
    var engine: WebEngine? = null

    var tab by mutableStateOf(Tab.SPACES)
    var libraryTab by mutableStateOf(LibraryTab.BOOKMARKS)
    var focusedCardId by mutableStateOf<String?>(null)
    var editMode by mutableStateOf(false)
    var sheet by mutableStateOf<Sheet?>(null)
    var permissionAsk by mutableStateOf<WebPermissionAsk?>(null)
    /** Bumped to ask Explorar to focus its omnibox. */
    var omniboxRequest by mutableStateOf(0)
    /** Bumped when Espacios is tapped again: scroll the board to the top. */
    var scrollTopRequest by mutableStateOf(0)

    private var pollJob: Job? = null

    init {
        pollDownloads()
    }

    // --- Navigation ---------------------------------------------------------

    fun selectTab(t: Tab) {
        if (focusedCardId != null) closeFocus()
        if (t != Tab.SPACES) editMode = false
        tab = t
    }

    fun focus(cardId: String) {
        editMode = false
        focusedCardId = cardId
    }

    fun closeFocus() {
        focusedCardId?.let { engine?.capture(it) }
        focusedCardId = null
    }

    /** Opens [url] as a new web card of the active space and focuses it. */
    fun openUrl(url: String, size: CardSize = CardSize.S1x1) {
        val space = store.current.activeSpace
        focus(store.addWebCard(space.id, url, size).id)
    }

    fun openInput(text: String) {
        if (text.isBlank()) return
        openUrl(resolveInput(text, store.current.settings.searchEngine))
    }

    fun openInputSized(text: String, size: CardSize) {
        if (text.isBlank()) return
        openUrl(resolveInput(text, store.current.settings.searchEngine), size)
    }

    fun startSearch() {
        selectTab(Tab.EXPLORE)
        omniboxRequest++
    }

    // --- Cards (with undo) --------------------------------------------------

    fun closeCard(cardId: String) {
        if (focusedCardId == cardId) focusedCardId = null
        engine?.close(cardId)
        val removed = store.removeCard(cardId) ?: return
        val what = if (removed.card.isGroup) "Grupo eliminado" else "Tarjeta cerrada"
        snackbars.show(what, "Deshacer", onTimeout = { engine?.forget(cardId) }) { store.restoreCard(removed) }
    }

    fun moveCard(card: Card, targetSpaceId: String) {
        val target = store.current.spaces.firstOrNull { it.id == targetSpaceId } ?: return
        if (store.moveCardToSpace(card.id, targetSpaceId)) {
            snackbars.show("Movida a «${target.name}»", "Ir al espacio") { store.setActiveSpace(targetSpaceId) }
        } else {
            snackbars.show("No se puede mover entre un espacio privado y uno público")
        }
    }

    fun togglePin(card: Card) {
        store.setPinned(card.id, !card.pinned)
        snackbars.show(if (card.pinned) "Tarjeta desfijada" else "Tarjeta fijada arriba")
    }

    fun updateWidget(card: Card, json: String) {
        store.setWidgetData(card.id, json)
        if (card.widget == WidgetType.WEATHER) {
            val city = runCatching { JSONObject(json).optString("city") }.getOrDefault("")
            if (city.isNotBlank()) store.renameCard(card.id, card.title, city)
        }
    }

    fun refreshBoard() {
        val space = store.current.activeSpace
        space.cards.filter { it.widget != null }.forEach { widgets.ensure(it, force = true) }
        engine?.refreshPreviews()
    }

    // --- Library (with undo) ------------------------------------------------

    fun deleteBookmark(url: String) {
        val (i, b) = store.removeBookmark(url) ?: return
        snackbars.show("Marcador eliminado", "Deshacer") { store.restoreBookmark(i, b) }
    }

    fun deleteHistory(entry: io.github.bagpotato.starlight.data.HistoryEntry) {
        val i = store.removeHistory(entry)
        snackbars.show("Eliminado del historial", "Deshacer") { store.restoreHistory(i, entry) }
    }

    fun deleteDownload(id: Long) {
        val (i, d) = store.removeDownload(id) ?: return
        snackbars.show("Quitada de la lista (el archivo se conserva)", "Deshacer") { store.restoreDownload(i, d) }
    }

    fun saveToBookmarks(url: String, title: String) {
        store.addBookmark(url, title)
        snackbars.show("Guardado en Marcadores", "Ver") { selectTab(Tab.LIBRARY); libraryTab = LibraryTab.BOOKMARKS }
    }

    fun downloadStarted(entry: DownloadEntry) {
        store.addDownload(entry)
        snackbars.show("Descargando ${entry.title}", "Ver") { selectTab(Tab.LIBRARY); libraryTab = LibraryTab.DOWNLOADS }
        pollDownloads()
    }

    fun pollDownloads() {
        if (pollJob?.isActive == true) return
        pollJob = viewModelScope.launch {
            while (downloads.poll(store.current.downloads.map { it.systemId })) delay(1000)
        }
    }
}
