package dev.talkloft.android.ui

import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft
import kotlinx.coroutines.launch

/**
 * 일반(D-75): 화면 언어(시스템의 앱별 언어 화면 — Android 13 이상, 기기 설정 `ui.language` 는 읽지도 쓰지도 않는다), 진단 정보
 * 내보내기(시스템 공유 창), 판 정보·라이선스.
 */
@Composable
fun GeneralScreen(talkloft: Talkloft, env: AppEnv, onBack: () -> Unit, onAbout: () -> Unit) {
    val scope = rememberCoroutineScope()
    var message by remember { mutableStateOf<Message?>(null) }
    val subject = stringResource(R.string.diag_subject)
    ScreenFrame(stringResource(R.string.screen_general), onBack) {
        SectionTitle(stringResource(R.string.general_language))
        if (env.languagePicker) {
            // Android 13 아래: 앱 안에서 고른다(앱 SharedPreferences 에만, 설정 DB·동기화에 없음).
            val current = remember { env.language() }
            Choice(
                AppLanguage.entries,
                current,
                label = {
                    stringResource(
                        when (it) {
                            AppLanguage.SYSTEM -> R.string.general_language_system
                            AppLanguage.KO -> R.string.general_language_ko
                            AppLanguage.EN -> R.string.general_language_en
                        },
                    )
                },
                tag = { "app_language_${it.name}" },
            ) { if (it != current) env.setLanguage(it) }
        } else {
            OutlinedButton(
                onClick = { env.device.openAppLocaleSettings() },
                modifier = Modifier.testTag("general_language"),
            ) { Text(stringResource(R.string.general_language_open)) }
        }
        SectionTitle(stringResource(R.string.diag_title))
        Hint(stringResource(R.string.diag_hint))
        ActionButton(stringResource(R.string.diag_export), tag = "diag_export") {
            scope.launch {
                val files = runCatching { talkloft.diagnosticsSettings() }.getOrNull()
                val report = diagnosticsReport(env.facts(), env.dataDir, files, env.logLines())
                env.device.share(subject, report)
            }
        }
        MessageLine(message)
        SectionTitle(stringResource(R.string.about_title))
        NavRow(stringResource(R.string.about_open), subtitle = env.facts().appVersion, tag = "general_about", onClick = onAbout)
    }
}

/** 고지 자산 이름(app/build.gradle.kts 의 `noticesAsset`, 커밋한 ONNX Runtime 원문). */
object Notices {
    const val REPO = "notices/THIRD_PARTY_NOTICES.md"
    const val ONNX_LICENSE = "notices/onnxruntime-LICENSE.txt"
    const val ONNX_THIRD_PARTY = "notices/onnxruntime-ThirdPartyNotices.txt"
}

/**
 * 판 정보·라이선스(D-75 「배포와 서명」): 저장소 `THIRD_PARTY_NOTICES.md` 그대로, ONNX Runtime 1.24.2 의 `LICENSE`(MIT)와
 * `ThirdPartyNotices.txt`(APK 에 `libonnxruntime.so` 가 실리므로 필요하다 — android.md 「릴리스 확인」), Android 의존
 * (Compose·CameraX·ZXing, Apache-2.0).
 */
@Composable
fun AboutScreen(env: AppEnv, onBack: () -> Unit) {
    var open by remember { mutableStateOf<String?>(null) }
    ScreenFrame(stringResource(R.string.about_title), onBack) {
        Text(stringResource(R.string.about_version, env.facts().appVersion), modifier = Modifier.testTag("about_version"))
        Hint(stringResource(R.string.about_license))
        Hint(stringResource(R.string.about_android_deps))
        for ((name, label) in listOf(
            Notices.REPO to R.string.about_notices,
            Notices.ONNX_LICENSE to R.string.about_onnx_license,
            Notices.ONNX_THIRD_PARTY to R.string.about_onnx_third_party,
        )) {
            NavRow(stringResource(label), tag = "about_${name.substringAfter('/')}") { open = if (open == name) null else name }
            if (open == name) {
                val text = remember(name) { env.asset(name) }
                if (text == null) {
                    MessageLine(Message(R.string.about_missing), error = true)
                } else {
                    // 원문 그대로 고정폭으로(ThirdPartyNotices 는 약 320 KB라 펼칠 때만 읽는다).
                    Text(text, fontFamily = FontFamily.Monospace, overflow = TextOverflow.Clip, modifier = Modifier.testTag("about_text"))
                }
            }
        }
    }
}
