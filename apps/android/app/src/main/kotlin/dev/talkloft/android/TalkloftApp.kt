package dev.talkloft.android

import android.app.Application
import dev.talkloft.android.bridge.AndroidHostInfo
import dev.talkloft.android.bridge.AppLog
import dev.talkloft.android.bridge.FileSecretStore
import dev.talkloft.android.bridge.KeystoreSecretCipher
import dev.talkloft.android.bridge.LogRing
import dev.talkloft.android.bridge.OpenResult
import dev.talkloft.android.bridge.PlatformTls
import dev.talkloft.android.bridge.RingLogSink
import dev.talkloft.android.bridge.TalkloftLoader
import dev.talkloft.android.bridge.TalkloftPaths
import dev.talkloft.ffi.LogLevel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import dev.talkloft.android.sync.AndroidClipPort
import dev.talkloft.android.sync.LinkCodeClipboard
import dev.talkloft.android.sync.SyncNotifyingTalkloft
import dev.talkloft.android.sync.SyncScheduler
import dev.talkloft.android.ui.SyncTasks
import dev.talkloft.android.sync.WorkManagerBackgroundSync

/**
 * 앱 프로세스에 하나인 core 를 든다(D-72 「앱 프로세스에 하나」). IME·화면·WorkManager 가 모두 이것을 쓴다.
 *
 * 여는 것은 프로세스가 뜰 때 한 번이고 메인 스레드를 막지 않는다. 결과는 [core] 로 본다.
 */
class TalkloftApp : Application() {
    val logRing = LogRing()

    // D-72: 릴리스 기본은 info.
    private val maxLevel = if (BuildConfig.DEBUG) LogLevel.DEBUG else LogLevel.INFO
    private val logSink by lazy { RingLogSink(logRing) }
    val log by lazy { AppLog(logSink, maxLevel) }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val _core = MutableStateFlow<CoreState>(CoreState.Opening)
    val core: StateFlow<CoreState> = _core

    /** 동기화를 부르는 때(D-75 작업 E): IME 가 뜰 때, 설정 화면을 열 때, 변경 5초 뒤, WorkManager 15분. */
    val sync by lazy {
        SyncScheduler(
            scope = scope,
            talkloft = { (core.value as? CoreState.Ready)?.talkloft },
            background = WorkManagerBackgroundSync(this),
            log = { log.info("talkloft_android::sync", it) },
        )
    }

    /** 화면보다 오래 사는 동기화 일(끊기, 릴레이 쓰기)과 그 결과. */
    val syncTasks by lazy { SyncTasks(scope) }

    /** 앞에 있는 이 앱의 화면 수(`MainActivity` 가 센다). 뒤에서는 클립보드를 읽지 못한다(Android 10+). */
    @Volatile var foregroundScreens = 0

    private val linkClipboard by lazy { LinkCodeClipboard(AndroidClipPort(this) { foregroundScreens > 0 }) }

    /** 연결 코드 「복사」: 민감 표시로 올리고 1분 뒤 아직 그 코드면 지운다(뒤에 있어 알 수 없으면 앞에 올 때 본다). */
    fun copyLinkCode(code: CharSequence) {
        linkClipboard.copy(code)
        scope.launch {
            delay(LinkCodeClipboard.CLEAR_AFTER_MS + 500)
            checkClipboard()
        }
    }

    /** 지울 때가 지난 연결 코드를 본다(복사 1분 뒤, 화면이 앞에 올 때). */
    fun checkClipboard() {
        if (linkClipboard.check()) log.info("talkloft_android::sync", "link code cleared from the clipboard")
    }

    override fun onCreate() {
        super.onCreate()
        val paths = TalkloftPaths.of(this)
        scope.launch {
            val result = TalkloftLoader.open(
                dataDir = paths.dataDir,
                secretStore = FileSecretStore(paths.secretsDir, KeystoreSecretCipher()),
                hostInfo = AndroidHostInfo(this@TalkloftApp),
                logSink = logSink,
                maxLevel = maxLevel,
                prepareNative = { PlatformTls.init(this@TalkloftApp) },
            )
            // 화면·IME 가 받는 파사드는 동기화 몫의 쓰기를 알린다(변경 5초 뒤의 동기화).
            _core.value = when (val state = CoreState.from(result)) {
                is CoreState.Ready -> CoreState.Ready(SyncNotifyingTalkloft(state.talkloft, sync::changed))
                else -> state
            }
            log.info("talkloft_android::app", "core open: ${CoreState.describe(result)}")
            if (result is OpenResult.Opened) {
                // 받아쓰기 세션의 조각 나누기(Silero) 모델. 키보드가 처음 마이크를 누르기 전에 한 번 알린다.
                val model = runCatching { VadModel.install(this@TalkloftApp) }.getOrNull()
                result.talkloft.setVadModel(model)
                log.info("talkloft_android::app", "vad model: ${if (model != null) "installed" else "missing"}")
                // 연결돼 있으면 주기 작업을 두고(이미 있으면 그대로), 아니면 지운다.
                sync.ensureSchedule()
            }
        }
    }
}
