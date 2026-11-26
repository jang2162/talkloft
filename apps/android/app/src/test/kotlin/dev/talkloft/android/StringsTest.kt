package dev.talkloft.android

import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.android.bridge.TalkloftLoader
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** 화면 언어(D-75 「언어」): 한국어 기기는 values-ko, 그 밖은 기본 자원(영어). */
@RunWith(AndroidJUnit4::class)
class StringsTest {
    private val context get() = ApplicationProvider.getApplicationContext<TalkloftApp>()

    private fun statusText(state: CoreState): String {
        val m = statusMessage(state)
        return context.getString(m.resId, *m.args)
    }

    @Test
    @Config(qualifiers = "ko")
    fun koreanDeviceGetsKorean() {
        assertEquals("여는 중이에요", statusText(CoreState.Opening))
        assertEquals(
            "이 빌드에는 talkloft 코어 라이브러리가 없어요.",
            statusText(CoreState.Unavailable(TalkloftLoader.CODE_NO_LIBRARY)),
        )
        assertEquals(
            "talkloft 코어의 보안 연결(TLS) 확인을 준비하지 못했어요.",
            statusText(CoreState.Unavailable(TalkloftLoader.CODE_PLATFORM_TLS)),
        )
    }

    @Test
    @Config(qualifiers = "fr")
    fun otherLanguagesFallBackToEnglish() {
        assertEquals("Opening…", statusText(CoreState.Opening))
        assertEquals(
            "Ready. Device ID 01FAKE",
            statusText(CoreState.Ready(FakeTalkloft(deviceId = "01FAKE"))),
        )
        assertEquals(
            "Could not open talkloft data (storage: settings_corrupt).",
            statusText(CoreState.Failed("storage", "settings_corrupt")),
        )
    }
}
