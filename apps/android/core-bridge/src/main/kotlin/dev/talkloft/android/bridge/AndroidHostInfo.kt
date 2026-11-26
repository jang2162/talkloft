package dev.talkloft.android.bridge

import android.content.Context
import android.os.Build
import android.provider.Settings
import dev.talkloft.ffi.HostInfo

/**
 * ffi 의 [HostInfo] 구현. 오류 타입이 없는 콜백이라 예외를 던지면 `openCore` 가 실패한다(ffi.md 「겉면」) —
 * 그래서 읽기 실패는 모두 다음 후보로 넘어간다.
 */
class AndroidHostInfo(context: Context) : HostInfo {
    private val appContext = context.applicationContext

    override fun deviceName(): String {
        // 사람이 설정에서 정한 기기 이름(API 25+)이 먼저, 없으면 모델 이름.
        val named = runCatching {
            Settings.Global.getString(appContext.contentResolver, Settings.Global.DEVICE_NAME)
        }.getOrNull()
        return pickDeviceName(named, Build.MODEL)
    }

    override fun platformName(): String = PLATFORM

    companion object {
        const val PLATFORM = "android"
        private const val FALLBACK = "Android"

        internal fun pickDeviceName(named: String?, model: String?): String =
            named?.trim()?.takeIf { it.isNotEmpty() }
                ?: model?.trim()?.takeIf { it.isNotEmpty() }
                ?: FALLBACK
    }
}
