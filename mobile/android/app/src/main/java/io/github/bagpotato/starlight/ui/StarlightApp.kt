package io.github.bagpotato.starlight.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.bagpotato.starlight.AppActions
import io.github.bagpotato.starlight.StarlightViewModel
import io.github.bagpotato.starlight.Tab
import io.github.bagpotato.starlight.data.PRIVATE_ACCENT
import io.github.bagpotato.starlight.web.WebEngine

/** Height of the tab bar without the system navigation inset. */
val TAB_BAR_HEIGHT = 64.dp

@Composable
fun StarlightApp(vm: StarlightViewModel, engine: WebEngine, actions: AppActions) {
    val state by vm.store.state.collectAsStateWithLifecycle()
    val space = state.activeSpace
    val dark = isDark(state.settings.theme)
    val accent = (if (space.private) PRIVATE_ACCENT else space.accent).toColor()

    SideEffect {
        engine.focusedId = vm.focusedCardId
        actions.setLightSystemBars(!dark)
    }
    LaunchedEffect(vm.focusedCardId, state) {
        val id = vm.focusedCardId
        if (id != null && state.findCard(id) == null) vm.focusedCardId = null
    }

    StarlightTheme(dark = dark, accent = accent) {
        val navInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val focused = vm.focusedCardId?.let(state::findCard)
        val focusedTab = focused?.let { engine.tab(it.second.id) }
        val tabBarVisible = focusedTab?.chromeCollapsed != true
        var fabVisible by remember { mutableStateOf(true) }
        val bottomChrome: Dp = navInset + TAB_BAR_HEIGHT

        BackHandler(enabled = vm.focusedCardId == null && (vm.editMode || vm.tab != Tab.SPACES)) {
            if (vm.editMode) vm.editMode = false else vm.selectTab(Tab.SPACES)
        }

        Box(Modifier.fillMaxSize()) {
            StarField(Modifier.fillMaxSize(), animate = state.settings.starfield && focused == null, tint = accent)

            Column(Modifier.fillMaxSize()) {
                if (vm.tab != Tab.AI) {
                    Header(
                        space = space,
                        tab = vm.tab,
                        editMode = vm.editMode,
                        blocked = engine.blockedTotal,
                        adblock = state.settings.adblock,
                        onPill = { vm.sheet = io.github.bagpotato.starlight.Sheet.SpaceSelector },
                        onSwipeSpace = { vm.store.cycleSpace(it) },
                        onEdit = { vm.editMode = !vm.editMode; if (vm.editMode) vm.tab = Tab.SPACES },
                        onSearch = vm::startSearch,
                        modifier = Modifier.statusBarsPadding(),
                    )
                }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    when (vm.tab) {
                        Tab.SPACES -> SpacesTab(state, vm, engine, bottomPadding = bottomChrome + 88.dp, onFabVisible = { fabVisible = it })
                        Tab.EXPLORE -> ExploreTab(state, vm, engine, actions, bottomPadding = bottomChrome + 16.dp)
                        Tab.LIBRARY -> LibraryTab(state, vm, actions, bottomPadding = bottomChrome + 16.dp)
                        Tab.AI -> AiTab(state, vm, engine, bottomPadding = bottomChrome)
                    }
                }
            }

            // Full-screen WebCard over the current tab.
            AnimatedContent(
                targetState = focused?.second?.id,
                transitionSpec = {
                    (scaleIn(tween(260), initialScale = 0.92f) + fadeIn(tween(200)))
                        .togetherWith(scaleOut(tween(220), targetScale = 0.94f) + fadeOut(tween(180)))
                },
                label = "webcard",
            ) { id ->
                val found = id?.let(state::findCard)
                if (found != null) {
                    WebCardScreen(
                        card = found.second,
                        space = found.first,
                        state = state,
                        vm = vm,
                        engine = engine,
                        actions = actions,
                        bottomInset = if (tabBarVisible) bottomChrome else navInset,
                    )
                }
            }

            // Bottom stack: FAB, snackbar, media pill, tab bar.
            Column(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                val showFab = vm.tab == Tab.SPACES && focused == null && vm.sheet == null && (fabVisible || vm.editMode)
                Row(Modifier.fillMaxWidth().padding(end = 16.dp)) {
                    Spacer(Modifier.weight(1f))
                    AnimatedVisibility(showFab, enter = scaleIn() + fadeIn(), exit = scaleOut() + fadeOut()) {
                        Fab(editMode = vm.editMode) {
                            if (vm.editMode) vm.editMode = false else vm.sheet = io.github.bagpotato.starlight.Sheet.AddToSpace
                        }
                    }
                }
                // Inside a web card, stay clear of the URL dock that sits above the tab bar.
                val dockLift = if (focused != null) (if (focusedTab?.chromeCollapsed == true) 30.dp else 60.dp) else 0.dp
                SnackbarRegion(vm.snackbars, Modifier.fillMaxWidth().padding(bottom = dockLift))
                val playingId = engine.playing.lastOrNull { it != vm.focusedCardId }
                val playingCard = playingId?.let(state::findCard)?.second
                AnimatedVisibility(playingCard != null && tabBarVisible, enter = slideInVertically { it } + fadeIn(), exit = slideOutVertically { it } + fadeOut()) {
                    if (playingCard != null) {
                        MediaPill(
                            card = playingCard,
                            tab = engine.tab(playingCard.id),
                            onOpen = { vm.focus(playingCard.id) },
                            onMute = { engine.setMuted(playingCard.id, !engine.tab(playingCard.id).mediaMuted) },
                            onStop = { engine.stopMedia(playingCard.id) },
                        )
                    }
                }
                AnimatedVisibility(tabBarVisible, enter = slideInVertically { it }, exit = slideOutVertically { it }) {
                    TabBar(
                        current = if (focused != null) null else vm.tab,
                        privateSpace = space.private,
                        downloads = vm.downloads.inProgress,
                        navInset = navInset,
                        onSelect = { t ->
                            if (t == Tab.SPACES && vm.tab == Tab.SPACES && focused == null) vm.scrollTopRequest++
                            vm.selectTab(t)
                        },
                        onMenu = { vm.sheet = io.github.bagpotato.starlight.Sheet.Menu },
                    )
                }
            }

            Sheets(state, vm, engine, actions)
            vm.permissionAsk?.let { ask ->
                PermissionDialog(ask, onAnswer = { granted ->
                    vm.permissionAsk = null
                    if (granted) actions.requestAndroidPermissions(ask.kinds) { ok -> ask.answer(ok) } else ask.answer(false)
                })
            }
        }
    }
}
