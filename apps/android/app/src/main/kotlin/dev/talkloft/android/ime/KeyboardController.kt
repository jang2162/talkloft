package dev.talkloft.android.ime

import android.view.KeyEvent
import dev.talkloft.android.bridge.DictatedText
import dev.talkloft.android.bridge.Dictation
import dev.talkloft.android.bridge.DictationListener
import dev.talkloft.android.bridge.DictationRequest
import dev.talkloft.android.bridge.DictationResult
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.DictationStatus
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.ProfileChoiceSource
import dev.talkloft.ffi.SessionState
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * 받아쓰기 키보드의 상태 기계(D-75 「녹음 흐름」·「입력」). IME 서비스는 OS 이벤트를 이것에 넘기고 [ui] 를 그린다.
 *
 * 모든 메서드와 [scope] 의 코루틴은 한 스레드(서비스는 메인 스레드)에서 돈다. 녹음 스레드는 [Dictation.feed] 만 부르고,
 * 세션 콜백은 [scope] 로 옮겨 온다. 시각은 [now](ms, 단조)로 주입한다 — hybrid 판정 시험이 시계를 정한다.
 *
 * 받아쓴 글은 [DictatedText] 로만 들고, 넣는 자리(`commitText`)에서만 꺼낸다. 로그에는 코드·글자 수만 남긴다.
 */
class KeyboardController(
    private val scope: CoroutineScope,
    /** 열린 core. 아직 열지 못했으면 `null`. */
    private val core: () -> Talkloft?,
    private val capture: AudioCapture,
    private val micPermission: () -> Boolean,
    private val now: () -> Long,
    private val log: (String) -> Unit = {},
    /** 녹음 시작·끝의 짧은 진동(시스템 햅틱 설정을 따르는 쪽이 구현). */
    private val haptic: () -> Unit = {},
) {
    private val _ui = MutableStateFlow(KeyboardUi())
    val ui: StateFlow<KeyboardUi> = _ui

    private var field: FieldInfo? = null
    private var target: InputTarget? = null

    /** 칩으로 고른 프로필. 그 입력 칸에서만 쓴다(D-75 「프로필 고르는 순서」). */
    private val chipByField = mutableMapOf<FieldKey, String>()

    private var run: Run? = null
    private var pending: PendingInsert? = null

    // --- 입력 칸 ---

    /** `onStartInputView`. 같은 칸이 다시 와도 된다. */
    fun onFieldStarted(info: FieldInfo, input: InputTarget) {
        field = info
        target = input
        val p = pending
        if (p != null) {
            // 「입력하지 못한 받아쓰기」 줄은 한 번 보인다. 이미 보인 뒤에 다시 열면 치운다(기록에는 남아 있다).
            if (p.shown) pending = null else p.shown = true
        }
        refresh(notice = null)
    }

    /**
     * `onFinishInputView`(키보드가 내려감, 다른 앱으로 감, 화면 꺼짐). 녹음 중이면 취소한다 — 넣을 칸이 사라졌다. 처리 중이면
     * 그대로 두고, 끝난 결과는 넣지 않고 「입력하지 못한 받아쓰기」로 남긴다(D-78 결정 6).
     */
    fun onFieldFinished() {
        val r = run
        if (r != null && r.phase.recording) cancelRun(r)
        // 처리 중에 내려갔다: 그 결과는 다시 올라와도(같은 칸·같은 연결이어도) 넣지 않는다. 기록 행은 처리가 끝나야 생기므로
        // FAILED 는 결과가 온 때 보낸다(D-78 결정 6).
        if (r != null && r.phase.processing) r.wentDown = true
        field = null
        target = null
        _ui.value = _ui.value.copy(notice = null)
    }

    // --- 마이크 단추(hybrid, D-75 사용자 결정 2) ---

    fun micDown() {
        val at = now()
        val r = run
        when {
            r == null -> begin(at)
            // 핸즈프리 녹음 중의 누름은 끝이다(데스크톱 hybrid 와 같다).
            r.phase == Phase.LISTENING && r.handsFree -> stop(r)
            r.phase.processing -> notice(Notice.BUSY)
            else -> {}
        }
    }

    fun micUp() {
        val r = run ?: return
        val down = r.downAt ?: return
        val held = now() - down
        r.downAt = null
        when (r.phase) {
            // 시작이 끝나기 전에 뗐다. 시작이 끝나면 판정한다.
            Phase.STARTING -> r.heldFor = held
            Phase.LISTENING -> if (held >= HOLD_MS) stop(r) else handsFree(r)
            else -> {}
        }
    }

    /** 녹음 중에만 보이는 취소 단추. */
    fun cancel() {
        val r = run ?: return
        if (r.phase.recording) cancelRun(r)
    }

    // --- 아래 줄 키 ---

    fun space() {
        target?.commitText(" ")
    }

    fun backspace() {
        target?.sendKey(KeyEvent.KEYCODE_DEL)
    }

    fun enter() {
        val t = target ?: return
        val f = field ?: return
        sendEnter(t, f.enterAction)
    }

    // --- 프로필 칩 ---

    /** `null` 이면 칩 선택을 지우고 앱 매칭으로 돌아간다. */
    fun chooseProfile(profileId: String?) {
        val key = field?.key ?: return
        if (profileId == null) chipByField.remove(key) else chipByField[key] = profileId
        refresh(notice = _ui.value.notice)
    }

    // --- 입력하지 못한 받아쓰기 ---

    /** 「넣기」: 같은 칸일 때만 보인다. 넣으면 `report_insert(INSERTED)` — `insert_failed` 가 `inserted` 가 된다(D-78). */
    fun insertPending() {
        val p = pending ?: return
        val t = target ?: return
        if (field?.key != p.field) return
        val enter = field?.enterAction ?: EnterAction.Newline
        if (insert(t, p.text, p.pressEnter, enter)) {
            pending = null
            report(p.utteranceId, InsertResult.INSERTED)
            refresh(notice = null)
        } else {
            refresh(notice = Notice.INSERT_FAILED)
        }
    }

    fun dismissPending() {
        pending = null
        refresh(notice = _ui.value.notice)
    }

    // --- 안쪽 ---

    private fun begin(at: Long) {
        val f = field ?: return
        val blocked = when {
            f.isPassword -> Notice.PASSWORD
            !micPermission() -> Notice.MIC_PERMISSION
            else -> null
        }
        if (blocked != null) return notice(blocked)
        val talkloft = core() ?: return notice(Notice.CORE_UNAVAILABLE)
        val r = Run(field = f.key, target = target, downAt = at, recordHistory = !f.isIncognito)
        run = r
        show(r, notice = null)
        val request = DictationRequest(
            appPackage = f.packageName,
            profileId = chipByField[f.key],
            recordHistory = r.recordHistory,
        )
        scope.launch {
            val dictation = try {
                talkloft.startDictation(request, Listener(r))
            } catch (e: TalkloftException.NotReady) {
                log("dictation not started: ${e.reason}")
                return@launch end(r, Notice.notReady(e.reason))
            } catch (e: TalkloftException) {
                log("dictation not started: ${e.javaClass.simpleName}")
                return@launch end(r, Notice.FAILED)
            }
            if (run !== r || r.cancelled) {
                // 시작하는 사이 취소됐거나 칸이 사라졌다.
                dictation.cancel()
                dictation.close()
                return@launch
            }
            r.dictation = dictation
            val opened = capture.start { pcm, rate ->
                // 녹음 스레드다. 여기서 빠져나간 예외는 앱을 죽인다 — 멈춘 뒤 늦게 온 덩이가 닫힌 세션에 닿는 경우(uniffi 의
                // 닫힌 객체는 TalkloftException 이 아닌 예외를 던진다)까지 모두 잡는다.
                try {
                    dictation.feed(pcm, rate)
                } catch (e: Exception) {
                    log("pcm not accepted: ${e.javaClass.simpleName}")
                }
            }
            if (!opened) {
                dictation.cancel()
                dictation.close()
                return@launch end(r, Notice.MIC_FAILED)
            }
            r.phase = Phase.LISTENING
            r.since = now()
            haptic()
            show(r)
            r.heldFor?.let { held -> if (held >= HOLD_MS) stop(r) else handsFree(r) }
        }
    }

    /** 짧게 탭했다: 다시 누를 때까지 듣는다. */
    private fun handsFree(r: Run) {
        r.handsFree = true
        show(r)
    }

    private fun stop(r: Run) {
        val dictation = r.dictation ?: return
        capture.stop()
        haptic()
        r.phase = Phase.TRANSCRIBING
        show(r)
        scope.launch {
            val result = try {
                dictation.finish()
            } catch (ignored: TalkloftException.Cancelled) {
                null
            } catch (e: TalkloftException) {
                log("dictation failed: ${e.javaClass.simpleName}")
                dictation.close()
                return@launch end(r, Notice.FAILED)
            }
            dictation.close()
            if (result == null) return@launch end(r, null)
            finished(r, result)
        }
    }

    private fun finished(r: Run, result: DictationResult) {
        log("dictation finished: $result")
        when (result.status) {
            DictationStatus.INSERT -> {
                val text = result.text ?: return end(r, Notice.FAILED)
                val t = target
                val f = field
                // 처리 중 키보드가 내려갔거나 다른 칸·연결로 바뀌었으면 넣지 않는다(D-75 「녹음 흐름」, D-11 과 같은 생각).
                val same = !r.wentDown && t != null && f != null && f.key == r.field && t == r.target
                if (same && insert(t, text, result.pressEnter, f.enterAction)) {
                    report(result.utteranceId, InsertResult.INSERTED)
                    end(r, null)
                } else {
                    report(result.utteranceId, InsertResult.FAILED)
                    pending = PendingInsert(result.utteranceId, text, r.field, result.pressEnter, shown = f != null)
                    end(r, if (same) Notice.INSERT_FAILED else null)
                }
            }
            DictationStatus.EMPTY -> end(r, Notice.EMPTY)
            DictationStatus.FAILED -> end(r, Notice.sttFailed(result.sttFailure))
            DictationStatus.CANCELLED -> end(r, null)
        }
    }

    private fun cancelRun(r: Run) {
        r.cancelled = true
        capture.stop()
        r.dictation?.let {
            it.cancel()
            it.close()
        }
        end(r, null)
    }

    private fun end(r: Run, notice: Notice?) {
        if (run === r) run = null
        refresh(notice)
    }

    /**
     * 띄어쓰기(host 규칙) → `commitText` → `press_enter`. 붙인 공백은 입력에만 쓴다(기록의 최종 글은 Rust 가 이미 썼다).
     * 선택 텍스트를 지우지 않게 커서를 옮기는 일은 작업 C 몫이다.
     */
    private fun insert(t: InputTarget, text: DictatedText, pressEnter: Boolean, enter: EnterAction): Boolean {
        val talkloft = core() ?: return false
        val before = t.textBeforeCursor(1)
        val space = talkloft.needsLeadingSpace(before, text)
        val body = text.expose()
        val ok = t.commitText(if (space) " $body" else body)
        if (ok && pressEnter) sendEnter(t, enter)
        return ok
    }

    private fun sendEnter(t: InputTarget, action: EnterAction) {
        when (action) {
            EnterAction.Newline -> t.sendKey(KeyEvent.KEYCODE_ENTER)
            is EnterAction.Editor -> t.performEditorAction(action.id)
        }
    }

    private fun report(id: String, result: InsertResult) {
        val talkloft = core() ?: return
        scope.launch {
            try {
                talkloft.reportInsert(id, result)
            } catch (e: TalkloftException) {
                log("insert not reported: ${e.javaClass.simpleName}")
            }
        }
    }

    private fun notice(n: Notice) {
        _ui.value = _ui.value.copy(notice = n)
    }

    private fun show(r: Run, notice: Notice? = _ui.value.notice) {
        _ui.value = _ui.value.copy(
            phase = r.phase,
            recordingSince = r.since,
            level = r.level,
            handsFree = r.handsFree,
            notice = notice,
        )
    }

    /** 칸·프로필·「입력하지 못한 받아쓰기」 줄을 다시 셈한다. */
    private fun refresh(notice: Notice?) {
        val f = field
        val talkloft = core()
        val choice = if (f != null && talkloft != null) {
            runCatching { talkloft.chooseProfile(f.packageName, chipByField[f.key]) }.getOrNull()
        } else {
            null
        }
        val profiles = talkloft?.let { runCatching { it.profiles() }.getOrNull() }.orEmpty()
        val p = pending
        val r = run
        _ui.value = KeyboardUi(
            phase = r?.phase ?: Phase.IDLE,
            recordingSince = r?.since,
            level = r?.level ?: 0f,
            handsFree = r?.handsFree ?: false,
            notice = notice,
            passwordField = f?.isPassword == true,
            incognito = f?.isIncognito == true,
            profile = choice?.let { c ->
                ChipUi(c.profileId, profiles.firstOrNull { it.id == c.profileId }?.name ?: c.profileId, c.source)
            },
            profiles = profiles.filter { it.enabled }.map { ProfileItem(it.id, it.name) },
            pending = if (p != null && f != null) PendingLine(sameField = p.field == f.key) else null,
        )
    }

    private inner class Listener(private val r: Run) : DictationListener {
        override fun onState(state: SessionState) {
            scope.launch {
                if (run !== r) return@launch
                r.phase = when (state) {
                    SessionState.LISTENING -> return@launch
                    SessionState.TRANSCRIBING -> Phase.TRANSCRIBING
                    SessionState.CLEANING -> Phase.CLEANING
                    SessionState.WARMING -> Phase.WARMING
                }
                show(r)
            }
        }

        override fun onChunkTranscribed(transcribed: Int) {}

        override fun onLevel(level: Float) {
            scope.launch {
                if (run !== r || !r.phase.recording) return@launch
                r.level = level
                _ui.value = _ui.value.copy(level = level)
            }
        }
    }

    /** 받아쓰기 한 번의 상태. */
    private class Run(
        val field: FieldKey,
        val target: InputTarget?,
        /** 단추를 누른 시각. 떼면 `null`. */
        var downAt: Long?,
        val recordHistory: Boolean,
    ) {
        var phase = Phase.STARTING
        var dictation: Dictation? = null
        var handsFree = false
        var heldFor: Long? = null
        var since: Long? = null
        var level = 0f
        var cancelled = false

        /** 처리 중에 키보드가 내려간 적이 있다. */
        var wentDown = false
    }

    private class PendingInsert(
        val utteranceId: String,
        val text: DictatedText,
        val field: FieldKey,
        val pressEnter: Boolean,
        var shown: Boolean,
    )

    companion object {
        /** hybrid 의 길게 누름 기준. 데스크톱 hybrid 와 같은 0.5초, 경계를 포함한다(hotkeys-profiles.md). */
        const val HOLD_MS = 500L
    }
}

enum class Phase(val recording: Boolean, val processing: Boolean) {
    IDLE(false, false),

    /** 단추를 눌렀고 core 가 세션을 여는 중. */
    STARTING(true, false),
    LISTENING(true, false),
    TRANSCRIBING(false, true),
    CLEANING(false, true),
    WARMING(false, true),
}

/** 키보드에 보이는 한 줄 알림. 문구는 화면이 코드로 고른다. */
enum class Notice(val openApp: Boolean = false) {
    PASSWORD,
    MIC_PERMISSION(openApp = true),
    CORE_UNAVAILABLE(openApp = true),
    NO_STT(openApp = true),
    NO_LOCAL_STT,
    VAD_FAILED,
    BUSY,
    MIC_FAILED,
    EMPTY,
    STT_TIMEOUT,
    STT_UNAVAILABLE,
    STT_AUTH(openApp = true),
    STT_FAILED,
    FAILED,
    INSERT_FAILED,
    ;

    companion object {
        fun notReady(reason: String): Notice = when (reason) {
            "no_stt" -> NO_STT
            "no_local_stt" -> NO_LOCAL_STT
            "vad_failed" -> VAD_FAILED
            "busy" -> BUSY
            else -> FAILED
        }

        fun sttFailed(code: String?): Notice = when (code) {
            "fallback_timeout" -> STT_TIMEOUT
            "fallback_unavailable" -> STT_UNAVAILABLE
            "fallback_auth" -> STT_AUTH
            else -> STT_FAILED
        }
    }
}

data class ChipUi(val profileId: String, val name: String, val source: ProfileChoiceSource)

data class ProfileItem(val id: String, val name: String)

data class PendingLine(val sameField: Boolean)

data class KeyboardUi(
    val phase: Phase = Phase.IDLE,
    val recordingSince: Long? = null,
    val level: Float = 0f,
    val handsFree: Boolean = false,
    val notice: Notice? = null,
    val passwordField: Boolean = false,
    /** 시크릿 칸: 위 줄에 「기록하지 않음」. */
    val incognito: Boolean = false,
    val profile: ChipUi? = null,
    val profiles: List<ProfileItem> = emptyList(),
    val pending: PendingLine? = null,
)
