package dev.talkloft.android.bridge

import dev.talkloft.ffi.HostInfo
import dev.talkloft.ffi.LogLevel
import dev.talkloft.ffi.LogSink
import dev.talkloft.ffi.SecretStore
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.ffi.installLogSink
import dev.talkloft.ffi.openCore
import java.io.File

/** [TalkloftLoader.open] 의 결과. 화면은 [Unavailable]·[Failed] 의 `code` 로 문구를 고른다. */
sealed interface OpenResult {
    data class Opened(val talkloft: Talkloft) : OpenResult

    /** 네이티브 라이브러리를 읽지 못했다(이 APK 에 `.so` 가 없음, 바인딩과 `.so` 의 판이 맞지 않음). */
    data class Unavailable(val code: String) : OpenResult

    /** core 가 열기를 거절했다(`TalkloftException` 의 갈래와 코드). */
    data class Failed(val kind: String, val code: String) : OpenResult
}

/**
 * 실제 파사드를 연다. 앱 프로세스에 하나(D-72 「앱 프로세스에 하나」)를 지키는 것은 부르는 쪽(Application)이다.
 *
 * 로그 출구는 프로세스에 한 번만 걸 수 있으므로(두 번째는 `log_sink_installed`) 여기서 한 번 걸고 기억한다.
 */
object TalkloftLoader {
    @Volatile private var logSinkInstalled = false

    /**
     * @param prepareNative `openCore` 앞에 한 번 부르는 네이티브 준비. 앱은 `{ PlatformTls.init(context) }` 를 넘긴다
     *   (Android 의 Rust 는 TLS 검증기 초기화 없이는 열기를 거절한다). JVM 호스트 시험은 넘기지 않는다 — 호스트 빌드의
     *   ffi 에는 그 초기화가 없다. 여기서 난 `RuntimeException` 은 [CODE_PLATFORM_TLS] 다.
     */
    suspend fun open(
        dataDir: File,
        secretStore: SecretStore,
        hostInfo: HostInfo,
        logSink: LogSink,
        maxLevel: LogLevel,
        prepareNative: () -> Unit = {},
    ): OpenResult = try {
        installSinkOnce(logSink, maxLevel)
        if (!prepare(prepareNative)) {
            OpenResult.Unavailable(CODE_PLATFORM_TLS)
        } else if (!dataDir.isDirectory && !dataDir.mkdirs()) {
            OpenResult.Failed("storage", "data_dir")
        } else {
            OpenResult.Opened(RealTalkloft(openCore(dataDir.path, secretStore, hostInfo)))
        }
    } catch (e: TalkloftException) {
        OpenResult.Failed(kindOf(e), codeOf(e))
    } catch (_: LinkageError) {
        // UnsatisfiedLinkError(.so 없음), 그 뒤의 NoClassDefFoundError·ExceptionInInitializerError.
        OpenResult.Unavailable(CODE_NO_LIBRARY)
    } catch (_: RuntimeException) {
        // 생성 바인딩의 계약 판·체크섬 검사 실패(「UniFFI contract version mismatch」 등).
        OpenResult.Unavailable(CODE_MISMATCH)
    }

    /** `LinkageError` 는 그대로 던져 바깥에서 [CODE_NO_LIBRARY] 가 된다. */
    private fun prepare(prepareNative: () -> Unit): Boolean = try {
        prepareNative()
        true
    } catch (_: RuntimeException) {
        false
    }

    @Synchronized
    private fun installSinkOnce(sink: LogSink, maxLevel: LogLevel) {
        if (logSinkInstalled) return
        try {
            installLogSink(sink, maxLevel)
        } catch (e: TalkloftException.Internal) {
            if (e.code != "log_sink_installed") throw e
        }
        logSinkInstalled = true
    }

    const val CODE_NO_LIBRARY = "no_native_library"
    const val CODE_MISMATCH = "ffi_mismatch"
    const val CODE_PLATFORM_TLS = "platform_tls"

    internal fun kindOf(e: TalkloftException): String = when (e) {
        is TalkloftException.Config -> "config"
        is TalkloftException.Storage -> "storage"
        is TalkloftException.Network -> "network"
        is TalkloftException.Auth -> "auth"
        is TalkloftException.NotReady -> "not_ready"
        is TalkloftException.Sync -> "sync"
        is TalkloftException.RelayUnfinished, is TalkloftException.RelayKeyRequired -> "relay"
        is TalkloftException.Cancelled -> "cancelled"
        is TalkloftException.Internal -> "internal"
    }

    internal fun codeOf(e: TalkloftException): String = when (e) {
        is TalkloftException.Config -> e.code
        is TalkloftException.Storage -> e.code
        is TalkloftException.Network -> e.kind
        // 참조(`keychain:<이름>`)는 키 이름이라 화면에 보여도 되지만 코드 자리에는 갈래만 둔다.
        is TalkloftException.Auth -> "auth"
        is TalkloftException.NotReady -> e.reason
        is TalkloftException.Sync -> e.code
        is TalkloftException.RelayUnfinished -> e.code
        is TalkloftException.RelayKeyRequired -> "relay_key_required"
        is TalkloftException.Cancelled -> "cancelled"
        is TalkloftException.Internal -> e.code
    }
}
