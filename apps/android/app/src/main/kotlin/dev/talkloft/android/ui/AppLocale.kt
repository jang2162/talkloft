package dev.talkloft.android.ui

import android.content.Context
import android.content.res.Configuration
import android.os.Build
import java.util.Locale

/** 화면 언어 고르기(Android 13 아래만). 13 이상은 시스템 앱별 언어 화면이 정한다. */
enum class AppLanguage(val tag: String?) {
    SYSTEM(null),
    KO("ko"),
    EN("en"),
}

/**
 * Android 13 아래의 앱별 언어(D-75 「언어」, AppCompat 없이). 고른 값은 앱 SharedPreferences(`app_locale`, 백업은 매니페스트가
 * 끈다)에만 둔다 — 설정 DB(기기 설정 `ui.language` 포함)에 쓰지 않으므로 동기화·진단 사본에도 실리지 않는다(D-75: Android 는
 * `ui.language` 를 읽지도 쓰지도 않는다). `MainActivity`·IME 서비스가 `attachBaseContext` 에서 [wrap] 으로 적용한다 — core 가
 * 열리기 전에 도는 자리라 core 를 부르지 않는 것이 맞다.
 */
object AppLocale {
    const val PREFS = "app_locale"
    private const val KEY = "language"

    /** 이 판에서 앱이 고르기를 보이는가(13 이상은 시스템이 한다). */
    fun pickerShown(sdkInt: Int = Build.VERSION.SDK_INT): Boolean = sdkInt < Build.VERSION_CODES.TIRAMISU

    fun load(context: Context): AppLanguage =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null)
            ?.let { runCatching { AppLanguage.valueOf(it) }.getOrNull() } ?: AppLanguage.SYSTEM

    fun save(context: Context, language: AppLanguage) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
        // 시스템 언어를 따르면 키를 지운다(기본값을 값으로 굳히지 않는다).
        if (language == AppLanguage.SYSTEM) prefs.remove(KEY) else prefs.putString(KEY, language.name)
        prefs.apply()
    }

    /** 13 아래에서 고른 언어가 있으면 그 언어의 구성으로 감싼 문맥, 아니면 그대로. */
    fun wrap(base: Context, sdkInt: Int = Build.VERSION.SDK_INT): Context {
        if (!pickerShown(sdkInt)) return base
        val tag = load(base).tag ?: return base
        val config = Configuration(base.resources.configuration)
        config.setLocale(Locale.forLanguageTag(tag))
        return base.createConfigurationContext(config)
    }
}
