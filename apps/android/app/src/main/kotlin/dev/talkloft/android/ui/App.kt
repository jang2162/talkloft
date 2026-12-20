package dev.talkloft.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft

/** 앱 화면 하나(D-75 「설정 화면(첫 판)」). 저장 상태에는 [key] 만 남는다 — 기록 ID 밖의 내용은 없다. */
sealed class Dest(val key: String) {
    data object Home : Dest("home")
    data object Onboarding : Dest("onboarding")

    /** 홈의 「설정 도우미 다시 실행」: 전체 안내. */
    data object OnboardingFull : Dest("onboarding_full")
    data object Stt : Dest("stt")
    data object Llm : Dest("llm")
    data object Relay : Dest("relay")
    data object Sync : Dest("sync")
    data object Profiles : Dest("profiles")
    data class Profile(val id: String) : Dest("profile:$id")
    data object Dictionary : Dest("dictionary")
    data object History : Dest("history")
    data class HistoryItem(val id: String) : Dest("history:$id")
    data object General : Dest("general")
    data object About : Dest("about")

    companion object {
        fun of(key: String): Dest? = when {
            key.startsWith("profile:") -> Profile(key.removePrefix("profile:"))
            key.startsWith("history:") -> HistoryItem(key.removePrefix("history:"))
            else -> listOf(Home, Onboarding, OnboardingFull, Stt, Llm, Relay, Sync, Profiles, Dictionary, History, General, About)
                .firstOrNull { it.key == key }
        }
    }
}

/** 화면 쌓기. 맨 아래는 늘 [Dest.Home]. */
class Navigator(val stack: SnapshotStateList<Dest>) {
    val current: Dest get() = stack.last()

    fun go(dest: Dest) {
        if (current != dest) stack.add(dest)
    }

    fun back(): Boolean {
        if (stack.size <= 1) return false
        stack.removeAt(stack.lastIndex)
        return true
    }

    /** 첫 실행을 마치거나 닫으면 홈으로. */
    fun home() {
        stack.clear()
        stack.add(Dest.Home)
    }
}

private val StackSaver = listSaver<SnapshotStateList<Dest>, String>(
    save = { it.map(Dest::key) },
    restore = { keys -> mutableStateListOf<Dest>().apply { addAll(keys.mapNotNull(Dest::of).ifEmpty { listOf(Dest.Home) }) } },
)

/**
 * core 가 열린 뒤의 앱. 첫 실행이 열려야 하면(단계 기록 규칙, onboarding.md) 그것부터 연다. [start] 는 다른 입구(키보드의
 * 「기록에서 보기」)가 고른 화면이다.
 */
@Composable
fun TalkloftAppContent(talkloft: Talkloft, env: AppEnv, start: Dest? = null) {
    val stack = rememberSaveable(saver = StackSaver) { mutableStateListOf<Dest>(Dest.Home) }
    val nav = remember(stack) { Navigator(stack) }
    var decided by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (decided) return@LaunchedEffect
        decided = true
        if (start != null) {
            nav.go(start)
            return@LaunchedEffect
        }
        val state = env.onboarding.loadOrCreate(talkloft.startup().settingsCreated)
        val steps = visibleSteps(
            state.mode,
            env.device.keyboardEnabled(),
            env.device.micGranted(),
            hasStt(talkloft.deviceSettings(), talkloft.pipelineSettings()),
        )
        if (shouldOpenOnboarding(state, steps)) nav.go(Dest.Onboarding)
    }
    BackHandler(enabled = stack.size > 1) { nav.back() }
    val back: () -> Unit = { nav.back() }
    when (val dest = nav.current) {
        Dest.Home -> HomeScreen(talkloft, env, nav)
        Dest.Onboarding -> OnboardingScreen(talkloft, env, onClose = nav::home, full = false)
        Dest.OnboardingFull -> OnboardingScreen(talkloft, env, onClose = nav::home, full = true)
        Dest.Stt -> SttScreen(talkloft, env, back)
        Dest.Llm -> LlmScreen(talkloft, back)
        Dest.Relay -> RelayScreen(talkloft, env, back)
        Dest.Sync -> SyncScreen(talkloft, env, back)
        Dest.Profiles -> ProfilesScreen(talkloft, back) { nav.go(Dest.Profile(it)) }
        is Dest.Profile -> ProfileScreen(talkloft, env, dest.id, back)
        Dest.Dictionary -> DictionaryScreen(talkloft, back)
        Dest.History -> HistoryScreen(talkloft, back) { nav.go(Dest.HistoryItem(it)) }
        is Dest.HistoryItem -> HistoryItemScreen(talkloft, env, dest.id, back)
        Dest.General -> GeneralScreen(talkloft, env, back) { nav.go(Dest.About) }
        Dest.About -> AboutScreen(env, back)
    }
}

/** 홈: 준비 상태(할 일 줄, 누르면 그 화면)와 설정 화면 목록. 릴레이에 닿는지는 홈을 연 때 한 번 본다(규칙 11). */
@Composable
fun HomeScreen(talkloft: Talkloft, env: AppEnv, nav: Navigator) {
    var items by remember { mutableStateOf<List<ReadinessItem>?>(null) }
    val resumed = env.resumeCount()
    LaunchedEffect(resumed) {
        val settings = runCatching { talkloft.deviceSettings() }.getOrNull()
        val pipeline = runCatching { talkloft.pipelineSettings() }.getOrNull()
        if (settings == null || pipeline == null) return@LaunchedEffect
        val keys = runCatching { talkloft.apiKeys() }.getOrDefault(emptyList())
        val relay = pipeline.relay?.takeIf { pipeline.mode == "integrated" }
        val check = relay?.let { id -> runCatching { talkloft.checkRelay(id) } }
        // 키 때문에 묻지 않은 것은 「닿지 않음」이 아니다(D-93).
        val keyCode = (check?.exceptionOrNull() as? TalkloftException.Config)?.code?.takeIf { it in RELAY_KEY_CODES }
        val reachable = check?.takeIf { keyCode == null }?.isSuccess
        val sync = runCatching { talkloft.syncStatus() }.getOrNull()
        items = readiness(
            ReadinessInput(env.device.keyboardEnabled(), env.device.micGranted(), settings, pipeline, keys, reachable, sync, keyCode),
        )
    }
    ScreenFrame(stringResource(R.string.app_name), onBack = null) {
        SectionTitle(stringResource(R.string.home_readiness))
        when (val list = items) {
            null -> Hint(stringResource(R.string.home_checking))
            emptyList<ReadinessItem>() -> Text(stringResource(R.string.home_ready), modifier = Modifier.testTag("home_ready"))
            else -> {
                Text(pluralStringResource(R.plurals.home_todo, list.size, list.size))
                for (item in list) {
                    NavRow(stringResource(readinessText(item)), tag = "ready_${item.name}") { nav.go(item.target) }
                }
            }
        }
        OutlinedButton(onClick = { nav.go(Dest.OnboardingFull) }, modifier = Modifier.testTag("home_rerun")) {
            Text(stringResource(R.string.home_rerun))
        }
        SectionTitle(stringResource(R.string.home_settings))
        NavRow(stringResource(R.string.screen_stt), tag = "nav_stt") { nav.go(Dest.Stt) }
        NavRow(stringResource(R.string.screen_llm), tag = "nav_llm") { nav.go(Dest.Llm) }
        NavRow(stringResource(R.string.screen_relay), tag = "nav_relay") { nav.go(Dest.Relay) }
        NavRow(stringResource(R.string.screen_sync), tag = "nav_sync") { nav.go(Dest.Sync) }
        NavRow(stringResource(R.string.screen_profiles), tag = "nav_profiles") { nav.go(Dest.Profiles) }
        NavRow(stringResource(R.string.screen_dictionary), tag = "nav_dictionary") { nav.go(Dest.Dictionary) }
        NavRow(stringResource(R.string.screen_history), tag = "nav_history") { nav.go(Dest.History) }
        NavRow(stringResource(R.string.screen_general), tag = "nav_general") { nav.go(Dest.General) }
    }
}

/** 단추 하나(공용 크기). */
@Composable
fun ActionButton(text: String, tag: String, enabled: Boolean = true, onClick: () -> Unit) {
    Button(onClick = onClick, enabled = enabled, modifier = Modifier.testTag(tag)) { Text(text) }
}
