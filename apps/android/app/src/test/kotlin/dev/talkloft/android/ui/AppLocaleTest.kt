package dev.talkloft.android.ui

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** Android 13 아래의 앱별 언어(D-75 「언어」, AppCompat 없이): 앱 SharedPreferences 의 고르기를 구성 문맥으로 적용한다. */
@RunWith(AndroidJUnit4::class)
@Config(qualifiers = "fr")
class AppLocaleTest {
    private val context get() = ApplicationProvider.getApplicationContext<Context>()

    @Before
    fun clear() {
        context.getSharedPreferences(AppLocale.PREFS, Context.MODE_PRIVATE).edit().clear().commit()
    }

    @Test
    fun belowThirteenTheChosenLanguageWinsOverTheSystem() {
        AppLocale.save(context, AppLanguage.KO)
        val wrapped = AppLocale.wrap(context, sdkInt = 32)
        assertEquals("ko", wrapped.resources.configuration.locales[0].language)
        assertEquals("설정", wrapped.getString(R.string.home_settings))
        AppLocale.save(context, AppLanguage.EN)
        assertEquals("Settings", AppLocale.wrap(context, sdkInt = 26).getString(R.string.home_settings))
    }

    @Test
    fun followingTheSystemOrThirteenAndAboveLeaveTheContextAlone() {
        assertSame(context, AppLocale.wrap(context, sdkInt = 32))
        AppLocale.save(context, AppLanguage.KO)
        assertSame(context, AppLocale.wrap(context, sdkInt = 33))
        assertTrue(AppLocale.pickerShown(32))
        assertFalse(AppLocale.pickerShown(33))
        // 시스템 언어로 돌아가면 값 대신 키를 지운다.
        AppLocale.save(context, AppLanguage.SYSTEM)
        assertEquals(emptyMap<String, Any>(), context.getSharedPreferences(AppLocale.PREFS, Context.MODE_PRIVATE).all)
    }
}
