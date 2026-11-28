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
            _core.value = CoreState.from(result)
            log.info("talkloft_android::app", "core open: ${CoreState.describe(result)}")
            if (result is OpenResult.Opened) {
                // 받아쓰기 세션의 조각 나누기(Silero) 모델. 키보드가 처음 마이크를 누르기 전에 한 번 알린다.
                val model = runCatching { VadModel.install(this@TalkloftApp) }.getOrNull()
                result.talkloft.setVadModel(model)
                log.info("talkloft_android::app", "vad model: ${if (model != null) "installed" else "missing"}")
            }
        }
    }
}
