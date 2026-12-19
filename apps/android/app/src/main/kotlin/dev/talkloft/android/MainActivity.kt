package dev.talkloft.android

import android.content.Context
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.android.bridge.TalkloftLoader
import dev.talkloft.android.bridge.TalkloftPaths
import dev.talkloft.android.ui.AndroidDeviceProbe
import dev.talkloft.android.ui.AppEnv
import dev.talkloft.android.ui.AppLocale
import dev.talkloft.android.ui.Dest
import dev.talkloft.android.ui.DiagnosticsFacts
import dev.talkloft.android.ui.OnboardingStore
import dev.talkloft.android.ui.SyncHooks
import dev.talkloft.android.ui.TalkloftAppContent
import dev.talkloft.android.ui.TalkloftTheme
import dev.talkloft.ffi.SyncTrigger
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * 런처 화면이자 IME 의 설정 화면(D-75 「앱 구성」). core 가 열리면 첫 실행·홈·설정 화면(`ui/`)을, 열리지 않으면 core 상태 한 줄을
 * 보인다. 키보드의 「기록에서 보기」는 [EXTRA_DEST] 로 기록 화면을 연다.
 */
class MainActivity : ComponentActivity() {
    private val resumes = MutableStateFlow(0)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TalkloftApp
        val env = appEnv(this, app, resumes)
        val start = intent?.getStringExtra(EXTRA_DEST)?.let(Dest::of)
        setContent {
            val state by app.core.collectAsState()
            TalkloftTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    when (val s = state) {
                        is CoreState.Ready -> TalkloftAppContent(s.talkloft, env, start)
                        else -> CoreStatus(s)
                    }
                }
            }
        }
    }

    // 13 아래의 앱별 언어(AppLocale). core 를 부르지 않는다 — 아직 열리지 않았을 수 있다.
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLocale.wrap(newBase))
    }

    override fun onResume() {
        super.onResume()
        resumes.value++
        val app = application as TalkloftApp
        app.foregroundScreens++
        app.checkClipboard()
        // 설정 화면을 열 때의 동기화(D-72). 서버에 물을지는 Rust 가 정한다(연결 안 함·첫 동기화 고르기 기다림이면 묻지 않음,
        // 앱 전환·권한 창에서 돌아올 때마다 묻지 않게 마지막으로 물은 지 1분이 지났을 때만).
        app.sync.trigger(SyncTrigger.SETTINGS_OPENED)
    }

    override fun onPause() {
        (application as TalkloftApp).foregroundScreens--
        super.onPause()
    }

    companion object {
        /** 열 화면(`Dest.key`). */
        const val EXTRA_DEST = "dev.talkloft.android.DEST"

        fun appEnv(context: Context, app: TalkloftApp, resumes: MutableStateFlow<Int>): AppEnv = AppEnv(
            device = AndroidDeviceProbe(context),
            onboarding = OnboardingStore(context.getSharedPreferences(OnboardingStore.PREFS, Context.MODE_PRIVATE)),
            dataDir = TalkloftPaths.of(context).dataDir,
            facts = {
                DiagnosticsFacts(
                    appVersion = BuildConfig.VERSION_NAME,
                    versionCode = BuildConfig.VERSION_CODE.toLong(),
                    buildType = BuildConfig.BUILD_TYPE,
                    sdkInt = Build.VERSION.SDK_INT,
                    device = "${Build.MANUFACTURER} ${Build.MODEL}",
                    coreState = when (val s = app.core.value) {
                        is CoreState.Ready -> "ready"
                        CoreState.Opening -> "opening"
                        is CoreState.Unavailable -> "unavailable ${s.code}"
                        is CoreState.Failed -> "failed ${s.kind} ${s.code}"
                    },
                )
            },
            logLines = { app.logRing.snapshot() },
            asset = { name -> runCatching { context.assets.open(name).bufferedReader().use { it.readText() } }.getOrNull() },
            resumes = resumes,
            languagePicker = AppLocale.pickerShown(),
            setLanguage = { language ->
                AppLocale.save(context, language)
                (context as? android.app.Activity)?.recreate()
            },
            language = { AppLocale.load(context) },
            sync = SyncHooks(
                ensureSchedule = { app.sync.ensureSchedule() },
                copyLinkCode = { app.copyLinkCode(it) },
                // 연결 흐름을 떠난 뒤의 한 번은 간격 없이(PERIODIC) — 방금 화면을 열 때 물었어도 기본(합치기)으로 한 번 돈다.
                requestSync = { app.sync.trigger(SyncTrigger.PERIODIC) },
                tasks = app.syncTasks,
            ),
        )
    }
}

@Composable
fun CoreStatus(state: CoreState) {
    val message = statusMessage(state)
    Column(modifier = Modifier.padding(24.dp)) {
        Text(text = stringResource(R.string.core_status_title), style = MaterialTheme.typography.titleLarge)
        Text(text = stringResource(message.resId, *message.args), modifier = Modifier.padding(top = 8.dp))
    }
}

/** 상태 → 문자열 자원과 인자. 문구는 오류 코드로 고른다(D-72 「오류」: Rust 는 문장을 넘기지 않는다). */
class StatusMessage(@StringRes val resId: Int, vararg val args: Any)

fun statusMessage(state: CoreState): StatusMessage = when (state) {
    CoreState.Opening -> StatusMessage(R.string.core_status_opening)
    is CoreState.Ready -> StatusMessage(R.string.core_status_ready, state.talkloft.deviceId())
    is CoreState.Unavailable -> when (state.code) {
        TalkloftLoader.CODE_MISMATCH -> StatusMessage(R.string.core_status_mismatch)
        TalkloftLoader.CODE_PLATFORM_TLS -> StatusMessage(R.string.core_status_platform_tls)
        else -> StatusMessage(R.string.core_status_no_library)
    }
    is CoreState.Failed -> StatusMessage(R.string.core_status_failed, state.kind, state.code)
}

@Preview
@Composable
private fun CoreStatusPreview() {
    TalkloftTheme { CoreStatus(CoreState.Ready(FakeTalkloft())) }
}
