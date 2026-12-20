package dev.talkloft.android.ui

import kotlinx.coroutines.launch
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.CoroutineScope
import android.Manifest
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import dev.talkloft.ffi.SyncDisconnectView
import java.io.File

/** 런처에 보이는 앱 하나(프로필 대상 앱 고르기). 목록은 화면을 연 때 한 번 읽고 로그에 남기지 않는다(D-75). */
data class LauncherApp(val packageName: String, val label: String)

/** 화면이 OS 에 묻거나 맡기는 것. 시험은 가짜를 넣는다(에뮬레이터 없이, D-75 「시험과 확인」). */
interface DeviceProbe {
    /** 이 키보드가 시스템 입력기 목록에서 켜져 있다. */
    fun keyboardEnabled(): Boolean

    /** 지금 고른 입력기가 이 키보드다(첫 실행 「해 보기」). */
    fun keyboardSelected(): Boolean
    fun micGranted(): Boolean
    fun cameraGranted(): Boolean
    fun openInputMethodSettings()
    fun showInputMethodPicker()
    fun openAppDetails()

    /** 앱별 언어 화면(Android 13 이상). 없으면 `false`. */
    fun openAppLocaleSettings(): Boolean
    fun launcherApps(): List<LauncherApp>

    /** 사람이 「복사」를 눌렀을 때만. Android 13 이상은 클립보드 미리보기에 내용이 보이지 않게 표시한다(D-75 「클립보드」). */
    fun copySensitive(text: CharSequence)

    /** 시스템 공유 창(진단 정보 내보내기). */
    fun share(subject: String, text: String)
}

/** 화면 전체가 쓰는 것. */
class AppEnv(
    val device: DeviceProbe,
    val onboarding: OnboardingStore,
    val dataDir: File,
    val facts: () -> DiagnosticsFacts,
    val logLines: () -> List<String>,
    /** APK 자산의 글(고지). 없으면 `null`. */
    val asset: (String) -> String?,
    /** 화면이 다시 앞에 올 때마다 하나씩 는다(시스템 설정에서 돌아옴 → 다시 확인). */
    val resumes: StateFlow<Int> = MutableStateFlow(0),
    /** 13 아래면 일반 화면이 앱 언어 고르기를 보인다([AppLocale]). */
    val languagePicker: Boolean = false,
    val setLanguage: (AppLanguage) -> Unit = {},
    val language: () -> AppLanguage = { AppLanguage.SYSTEM },
    /** 동기화 화면이 앱 프로세스에 맡기는 것(주기 작업, 클립보드, 곧 한 번 동기화). */
    val sync: SyncHooks = SyncHooks(),
) {
    @Composable
    fun resumeCount(): Int = resumes.collectAsState().value
}

/**
 * 화면보다 오래 사는 동기화 일과 그 결과. 화면이 다시 만들어져도(회전) 끊기·릴레이 쓰기가 끝까지 돌고 결과 알림이 남는다.
 * 앱 프로세스에 하나다([dev.talkloft.android.TalkloftApp]).
 */
class SyncTasks(private val scope: CoroutineScope) {
    val notice = MutableStateFlow<Notice?>(null)

    /** 끊기가 릴레이에 막힌 까닭. 「그래도 끊기」를 받는 동안 남는다. */
    val blocked = MutableStateFlow<SyncDisconnectView.RelayBlocked?>(null)
    val busy = MutableStateFlow(false)

    /** 끝난 일의 수. 화면은 이 값이 바뀌면 상태를 다시 읽는다. */
    val finished = MutableStateFlow(0)

    fun run(work: suspend () -> Unit): Job {
        busy.value = true
        return scope.launch {
            work()
            busy.value = false
            finished.value++
        }
    }

    /** 화면을 떠날 때. */
    fun forget() {
        notice.value = null
        blocked.value = null
    }
}

/**
 * 동기화 화면 → 앱 프로세스(D-75 작업 E). 시험은 기본값(아무것도 안 함)이나 기록하는 가짜를 넣는다.
 *
 * - [ensureSchedule]: 연결 상태에 맞춰 WorkManager 15분 주기 작업을 두거나 지운다(연결·끊기 뒤).
 * - [copyLinkCode]: 연결 코드를 민감 표시와 함께 클립보드에 올리고 1분 뒤 아직 그 코드면 지운다.
 * - [requestSync]: 연결 흐름을 떠난 뒤 곧 한 번 동기화한다(기본: 합치기).
 */
class SyncHooks(
    val ensureSchedule: () -> Unit = {},
    val copyLinkCode: (CharSequence) -> Unit = {},
    val requestSync: () -> Unit = {},
    val tasks: SyncTasks = SyncTasks(MainScope()),
)

class AndroidDeviceProbe(private val context: Context) : DeviceProbe {
    private val imm get() = context.getSystemService(InputMethodManager::class.java)

    override fun keyboardEnabled(): Boolean =
        imm?.enabledInputMethodList.orEmpty().any { it.packageName == context.packageName }

    override fun keyboardSelected(): Boolean =
        Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
            ?.startsWith(context.packageName + "/") == true

    override fun micGranted(): Boolean = granted(Manifest.permission.RECORD_AUDIO)

    override fun cameraGranted(): Boolean = granted(Manifest.permission.CAMERA)

    private fun granted(permission: String) =
        ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

    override fun openInputMethodSettings() = start(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))

    override fun showInputMethodPicker() {
        imm?.showInputMethodPicker()
    }

    override fun openAppDetails() =
        start(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))

    override fun openAppLocaleSettings(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
        start(Intent(Settings.ACTION_APP_LOCALE_SETTINGS, Uri.fromParts("package", context.packageName, null)))
        return true
    }

    override fun launcherApps(): List<LauncherApp> {
        val pm = context.packageManager
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        return pm.queryIntentActivities(intent, 0)
            .map { LauncherApp(it.activityInfo.packageName, it.loadLabel(pm).toString()) }
            .filter { it.packageName != context.packageName }
            .distinctBy { it.packageName }
            .sortedBy { it.label.lowercase() }
    }

    override fun copySensitive(text: CharSequence) {
        val clip = ClipData.newPlainText("talkloft", text)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        }
        context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(clip)
    }

    override fun share(subject: String, text: String) {
        val send = Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_SUBJECT, subject)
            .putExtra(Intent.EXTRA_TEXT, text)
        start(Intent.createChooser(send, subject))
    }

    private fun start(intent: Intent) {
        runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }
}
