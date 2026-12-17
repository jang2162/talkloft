package dev.talkloft.android.ime

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import dev.talkloft.android.CoreState
import dev.talkloft.android.MainActivity
import dev.talkloft.android.TalkloftApp
import dev.talkloft.ffi.SyncTrigger
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * 받아쓰기 키보드(D-75 「앱 구성」·사용자 결정 1). 입력 뷰는 Compose 이고, Activity 밖에서 Compose 를 돌리려고 서비스가
 * 뷰 트리 소유자(Lifecycle·SavedState·ViewModelStore) 셋을 직접 구현해 창의 뿌리 뷰에 붙인다.
 *
 * 포그라운드 서비스를 두지 않는다: 녹음은 키보드가 화면에 떠 있는 동안만 하고, 키보드가 내려가면 취소한다(D-75 「녹음 흐름」).
 * 이것이 실제 기기에서 마이크를 받는지는 사람이 기기로 확인한다(D-75 「확인할 것」 첫째).
 */
class TalkloftInputMethodService : InputMethodService(), LifecycleOwner, SavedStateRegistryOwner, ViewModelStoreOwner {
    private val lifecycleRegistry = LifecycleRegistry(this)
    private val savedState = SavedStateRegistryController.create(this)
    private val store = ViewModelStore()
    private val scope = MainScope()
    private var inputView: View? = null

    /** 지금 칸의 선택 끝(위치만, 글은 없다). */
    private var selectionEnd: Int? = null

    override val lifecycle: Lifecycle get() = lifecycleRegistry
    override val savedStateRegistry: SavedStateRegistry get() = savedState.savedStateRegistry
    override val viewModelStore: ViewModelStore get() = store

    private val app: TalkloftApp get() = application as TalkloftApp

    private val connectivity: ConnectivityManager? get() = getSystemService(ConnectivityManager::class.java)

    /** 기본 네트워크가 바뀌면 대기 화면의 연결 없음 경고를 다시 셈한다. 콜백은 시스템 스레드에서 오므로 메인으로 옮긴다. */
    private val networkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            scope.launch { controller.onNetworkChanged() }
        }

        override fun onLost(network: Network) {
            scope.launch { controller.onNetworkChanged() }
        }
    }

    lateinit var controller: KeyboardController
        private set

    // 13 아래의 앱별 언어(AppLocale): 키보드 문구도 앱 화면과 같은 언어로.
    override fun attachBaseContext(newBase: android.content.Context) {
        super.attachBaseContext(dev.talkloft.android.ui.AppLocale.wrap(newBase))
    }

    override fun onCreate() {
        super.onCreate()
        savedState.performRestore(null)
        // 서비스가 사는 동안 입력 뷰가 다시 만들어지므로 RESUMED 로 둔다. 끝은 onDestroy 의 ON_DESTROY 하나다.
        lifecycleRegistry.currentState = Lifecycle.State.RESUMED
        controller = KeyboardController(
            scope = scope,
            core = { (app.core.value as? CoreState.Ready)?.talkloft },
            capture = AudioRecordCapture(),
            micPermission = {
                ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
            },
            now = SystemClock::elapsedRealtime,
            log = { app.log.info("talkloft_android::ime", it) },
            haptic = { inputView?.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP) },
            // 기본 네트워크가 아예 없을 때만 「없음」이다. 읽지 못하면 모른다(경고하지 않는다). ACCESS_NETWORK_STATE 는 이미 있다.
            online = { runCatching { connectivity?.let { it.activeNetwork != null } }.getOrNull() },
        )
        runCatching { connectivity?.registerDefaultNetworkCallback(networkCallback) }
            .onFailure { app.log.info("talkloft_android::ime", "network callback not registered: ${it.javaClass.simpleName}") }
    }

    override fun onCreateInputView(): View {
        // Compose 는 창의 뿌리 뷰에서 소유자를 찾는다. IME 창이 다시 만들어질 때마다(onCreateInputView 반복) 다시 붙인다.
        window.window?.decorView?.let(::attachOwners)
        val view = ComposeView(this).apply {
            attachOwners(this)
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed)
            setContent {
                KeyboardScreen(
                    controller = controller,
                    now = SystemClock::elapsedRealtime,
                    onSwitchKeyboard = ::switchKeyboard,
                    onOpenApp = ::openApp,
                    onOpenHistory = ::openHistory,
                    onOpenNetworkSettings = ::openNetworkSettings,
                )
            }
        }
        inputView = view
        return view
    }

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        selectionEnd = info.initialSelEnd.takeIf { it >= 0 }
        // 연결이 없으면 앞 칸의 것을 들고 있지 않게 내려간 것으로 본다.
        val connection = currentInputConnection ?: return controller.onFieldFinished()
        controller.onFieldStarted(FieldInfo.of(info), ConnectionTarget(connection) { selectionEnd })
        // IME 가 뜰 때의 동기화(D-72, 마지막으로 물은 지 1분이 지났을 때만). 받아쓰기는 이것을 기다리지 않는다(백그라운드).
        if (!restarting) app.sync.trigger(SyncTrigger.KEYBOARD)
    }

    /** 선택 끝을 따라간다. `getExtractedText` 를 주지 않는 앱에서 선택을 끝으로 접을 때 쓴다(D-75 「입력」). */
    override fun onUpdateSelection(
        oldSelStart: Int,
        oldSelEnd: Int,
        newSelStart: Int,
        newSelEnd: Int,
        candidatesStart: Int,
        candidatesEnd: Int,
    ) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        selectionEnd = maxOf(newSelStart, newSelEnd).takeIf { it >= 0 }
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        controller.onFieldFinished()
        super.onFinishInputView(finishingInput)
    }

    override fun onDestroy() {
        runCatching { connectivity?.unregisterNetworkCallback(networkCallback) }
        controller.onFieldFinished()
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        store.clear()
        scope.cancel()
        super.onDestroy()
    }

    /** 앞 키보드로 돌아간다. 안 되면 시스템 입력기 고르기 창(D-75 「키보드 모양」). 받아쓰기 뒤 자동으로 하지 않는다. */
    private fun switchKeyboard() {
        val switched = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            switchToPreviousInputMethod()
        } else {
            false
        }
        if (!switched) getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
    }

    /** 「입력하지 못한 받아쓰기 · 기록에서 보기」: 앱의 기록 화면을 연다. */
    private fun openHistory() {
        startActivity(
            Intent(this, MainActivity::class.java)
                .putExtra(MainActivity.EXTRA_DEST, "history")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    /** 권한·STT 설정은 앱 화면에서 한다(IME 는 권한 창을 띄울 수 없다, D-75 「앱 구성」). */
    private fun openApp() {
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** 연결 없음 경고의 「설정 열기」: 시스템의 네트워크 설정. */
    private fun openNetworkSettings() {
        runCatching { startActivity(Intent(Settings.ACTION_WIRELESS_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    private fun attachOwners(view: View) {
        view.setViewTreeLifecycleOwner(this)
        view.setViewTreeSavedStateRegistryOwner(this)
        view.setViewTreeViewModelStoreOwner(this)
    }
}
