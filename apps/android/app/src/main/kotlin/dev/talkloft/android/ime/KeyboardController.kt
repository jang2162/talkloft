package dev.talkloft.android.ime

import android.view.KeyEvent
import dev.talkloft.android.bridge.DictatedText
import dev.talkloft.android.bridge.Dictation
import dev.talkloft.android.bridge.DictationListener
import dev.talkloft.android.bridge.DictationRequest
import dev.talkloft.android.bridge.DictationResult
import dev.talkloft.android.bridge.PreviewDraft
import dev.talkloft.android.bridge.PreviewSegment
import dev.talkloft.android.bridge.RelayLimit
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.DictationStatus
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.SttDisclosureView
import dev.talkloft.ffi.SttDestinationView
import dev.talkloft.ffi.PreviewResult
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
 * 받아쓴 글은 [DictatedText] 로만 들고, 넣는 자리(`commitText`)와 미리보기 띠가 그리는 자리에서만 꺼낸다. 로그에는
 * 코드·글자 수만 남긴다. 선택 텍스트는 녹음을 시작할 때 읽어 세션에 넘기기만 하고 들고 있지 않는다(D-75 사용자 결정 4).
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
    /** 기본 네트워크가 있는가. 모르면 `null` — 연결 없음 경고를 하지 않는다. */
    private val online: () -> Boolean? = { null },
) {
    private val _ui = MutableStateFlow(KeyboardUi())
    val ui: StateFlow<KeyboardUi> = _ui

    private var field: FieldInfo? = null
    private var target: InputTarget? = null

    /** 칩으로 고른 프로필. 그 입력 칸에서만 쓴다(D-75 「프로필 고르는 순서」). */
    private val chipByField = mutableMapOf<FieldKey, String>()

    private var run: Run? = null
    private var pending: PendingInsert? = null

    /** 열린 미리보기 띠(D-75 사용자 결정 3). 열린 동안 마이크 자리를 띠가 쓴다. */
    private var strip: Strip? = null

    /** 마지막으로 알린 릴레이 한도. 화면은 알림이 한도 알림일 때만 쓴다. */
    private var limit: RelayLimit? = null

    // --- 입력 칸 ---

    /** `onStartInputView`. 같은 칸이 다시 와도 된다. */
    fun onFieldStarted(info: FieldInfo, input: InputTarget) {
        // 띠가 열린 채 다른 칸·연결로 왔다(내려간다는 알림 없이): 내려간 것과 같다 — 넣지 않고 「입력하지 못한 받아쓰기」.
        strip?.let { s -> if (info.key != s.field || input != s.target) failStrip(s) }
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
        // 띠가 열린 채 내려갔다: 자동으로 넣지 않고 FAILED(작업 B 와 같은 규칙, D-78 결정 6). 띠에서 오간 결과가 넣을 글이다.
        strip?.let(::failStrip)
        field = null
        target = null
        _ui.value = _ui.value.copy(notice = null, preview = null)
    }

    /** 기본 네트워크가 바뀌었다. 대기 화면의 연결 없음 경고를 다시 셈한다. 키보드가 내려가 있으면 셀 것이 없다. */
    fun onNetworkChanged() {
        if (field == null) return
        refresh(notice = _ui.value.notice)
    }

    // --- 마이크 단추(hybrid, D-75 사용자 결정 2) ---

    fun micDown() {
        val at = now()
        val r = run
        when {
            // 띠가 마이크 자리를 쓰는 동안은 받아쓰지 않는다. 넣기·버리기로 닫는다.
            strip != null -> {}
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

    /**
     * 화면 읽기의 클릭(TalkBack 두 번 탭). 누름과 뗌이 한 시각이라 짧은 탭과 같다 — 시작이면 핸즈프리, 핸즈프리 녹음 중이면
     * 끝. 누르고 있는 녹음은 화면 읽기로 할 수 없지만 탭 두 번이 같은 받아쓰기를 한다.
     */
    fun micClick() {
        micDown()
        micUp()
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

    /**
     * 띠가 열린 동안은 「넣기」와 같다(D-85) — 칸의 동작을 보내면 메신저는 받아쓴 글 대신 칸의 기존 글(또는 빈 메시지)을
     * 전송한다. `press_enter` 도 넣기와 같이 따르고 ↵ 몫은 더하지 않는다.
     */
    fun enter() {
        if (strip != null) return previewInsert()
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

    // --- 미리보기 띠(D-75 사용자 결정 3) ---

    /** 조각을 눌렀다: 정리본 ↔ 원문. */
    fun previewToggle(index: Int) {
        val s = strip ?: return
        if (s.draft.toggle(index)) refresh(notice = _ui.value.notice)
    }

    /** 「넣기」. 넣으면 `report_preview(INSERTED)`, 넣지 못하면 `FAILED` 와 「입력하지 못한 받아쓰기」(작업 B 와 같다). */
    fun previewInsert() {
        val s = strip ?: return
        val t = target
        val f = field
        val text = s.draft.text()
        strip = null
        val same = t != null && f != null && f.key == s.field && t == s.target
        if (same && insert(t, text, s.pressEnter, f.enterAction)) {
            reportPreview(s, PreviewResult.INSERTED)
            refresh(notice = null)
        } else {
            reportPreview(s, PreviewResult.FAILED)
            pending = PendingInsert(s.utteranceId, text, s.field, s.pressEnter, shown = f != null)
            refresh(notice = if (same) Notice.INSERT_FAILED else null)
        }
    }

    /** 「버리기」. 결과는 기록에 남는다(`cancelled`, D-52). */
    fun previewDiscard() {
        val s = strip ?: return
        strip = null
        reportPreview(s, PreviewResult.DISCARDED)
        refresh(notice = null)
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
        // 선택 텍스트는 시작할 때 한 번 읽어 맥락으로 넘긴다(D-75 사용자 결정 4). 비밀번호 칸은 위에서 막혀 읽지 않는다.
        // 제외 앱·`context.selected_text`·`max_chars` 는 Rust 가 본다. 요청 밖에 들고 있지 않는다.
        val request = DictationRequest(
            appPackage = f.packageName,
            profileId = chipByField[f.key],
            selection = target?.selectedText()?.takeIf { it.isNotEmpty() },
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
                val draft = result.preview
                if (draft != null) {
                    // 미리보기: 같은 칸이면 띠를 연다. 띠를 띄울 칸이 없으면 바로 넣을 때와 같이 넣지 않고 FAILED.
                    if (same) return openStrip(r, result, draft, t)
                    draft.close()
                }
                if (same && insert(t, text, result.pressEnter, f.enterAction)) {
                    report(result.utteranceId, InsertResult.INSERTED)
                    end(r, limited(result, Notice.RELAY_LIMIT))
                } else {
                    report(result.utteranceId, InsertResult.FAILED)
                    pending = PendingInsert(result.utteranceId, text, r.field, result.pressEnter, shown = f != null)
                    end(r, if (same) Notice.INSERT_FAILED else null)
                }
            }
            DictationStatus.EMPTY -> end(r, Notice.EMPTY)
            DictationStatus.FAILED ->
                end(r, limited(result, Notice.RELAY_LIMIT_FAILED) ?: Notice.failed(result.sttFailure, result.relayOutcome))
            DictationStatus.CANCELLED -> end(r, null)
        }
    }

    private fun openStrip(r: Run, result: DictationResult, draft: PreviewDraft, t: InputTarget) {
        strip = Strip(result.utteranceId, draft, r.field, t, result.pressEnter, openedAt = now())
        end(r, limited(result, Notice.RELAY_LIMIT))
    }

    /** 이 결과가 릴레이 한도를 알릴 것이면 [notice]. */
    private fun limited(result: DictationResult, notice: Notice): Notice? {
        limit = result.relayLimit ?: return null
        return notice
    }

    /** 띠를 연 채 넣지 못하게 됐다(키보드가 내려감, 다른 칸·연결). 띠에서 오간 결과를 「입력하지 못한 받아쓰기」로 든다. */
    private fun failStrip(s: Strip) {
        strip = null
        pending = PendingInsert(s.utteranceId, s.draft.text(), s.field, s.pressEnter, shown = false)
        reportPreview(s, PreviewResult.FAILED)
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
     * 선택을 끝으로 접기 → 띄어쓰기(host 규칙) → `commitText` → `press_enter`. 붙인 공백은 입력에만 쓴다(기록의 최종 글은
     * Rust 가 이미 썼다). 선택을 접지 못하면 넣지 않는다 — `commitText` 가 사람이 고른 글을 지운다(D-75 「입력」).
     */
    private fun insert(t: InputTarget, text: DictatedText, pressEnter: Boolean, enter: EnterAction): Boolean {
        val talkloft = core() ?: return false
        if (!t.collapseSelection()) {
            log("selection not collapsed; not inserted")
            return false
        }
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

    /** 띠를 닫은 결과를 알리고 띠를 닫는다(핸들은 알린 뒤에 놓는다). */
    private fun reportPreview(s: Strip, result: PreviewResult) {
        val talkloft = core()
        if (talkloft == null) {
            s.draft.close()
            return
        }
        val ms = now() - s.openedAt
        scope.launch {
            try {
                talkloft.reportPreview(s.utteranceId, s.draft, result, ms)
            } catch (e: TalkloftException) {
                log("preview not reported: ${e.javaClass.simpleName}")
            } finally {
                s.draft.close()
            }
        }
    }

    private fun notice(n: Notice) {
        _ui.value = _ui.value.copy(notice = n)
    }

    private fun show(r: Run, notice: Notice? = _ui.value.notice) {
        _ui.value = _ui.value.copy(
            unready = null,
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
        val route = talkloft?.let { route(it, choice?.profileId) }
        _ui.value = KeyboardUi(
            phase = r?.phase ?: Phase.IDLE,
            recordingSince = r?.since,
            level = r?.level ?: 0f,
            handsFree = r?.handsFree ?: false,
            notice = notice,
            limit = limit,
            passwordField = f?.isPassword == true,
            incognito = f?.isIncognito == true,
            profile = choice?.let { c ->
                ChipUi(c.profileId, profiles.firstOrNull { it.id == c.profileId }?.name ?: c.profileId, c.source)
            },
            profiles = profiles.filter { it.enabled }.map { ProfileItem(it.id, it.name) },
            pending = if (p != null && f != null) PendingLine(sameField = p.field == f.key) else null,
            preview = strip?.let { PreviewUi(it.draft.segments()) },
            sendTo = route?.let(::sendTo),
            unready = if (f != null && !f.isPassword && r == null && strip == null) {
                unready(talkloft, route, choice?.let { c -> profiles.firstOrNull { it.id == c.profileId } })
            } else {
                null
            },
        )
    }

    /** 이 발화가 갈 곳(그 프로필, 없으면 기기 설정). 읽지 못했으면 `null`. */
    private fun route(talkloft: Talkloft, profileId: String?): Route? = runCatching {
        val pipeline = talkloft.pipelineDisclosure(profileId, null)
        Route(pipeline, if (pipeline == null) talkloft.sttDisclosure(profileId) else null)
    }.getOrNull()

    /**
     * 대기 화면에 처음부터 보일 「받아쓸 수 없는 까닭」: 시작할 때 막는 것(D-75 「녹음 흐름」) 가운데 누르기 전에 알 수 있는
     * 것(마이크 권한, STT 없음)과 연결 없음 경고. 끝까지 말한 뒤에야 알면 오디오를 보관하지 않으므로 다시 말해야 한다.
     *
     * 누름은 막지 않는다 — 누르면 시작이 늘 하던 대로 판정한다(권한·STT 는 거기서 막히고, 연결 없음은 막는 목록에 없다). 그래서 이
     * 판정이 틀려도 받아쓰기를 잃지 않는다. 판정할 수 없으면(core 없음, 읽기 실패, 연결을 모름) 까닭을 내지 않는다.
     */
    private fun unready(talkloft: Talkloft?, route: Route?, profile: ProfileView?): Notice? {
        if (!micPermission()) return Notice.MIC_PERMISSION
        if (talkloft == null || route == null) return null
        if (route.pipeline == null && route.stt == null) {
            // 이 기기 STT 방식(`local`)은 이 휴대폰에 없다(D-73) — 시작이 `no_local_stt` 로 막는 것과 같은 까닭을 보인다.
            val local = profile?.localStt ?: (runCatching { talkloft.deviceSettings().sttMode }.getOrNull() == "local")
            return if (local) Notice.NO_LOCAL_STT else Notice.NO_STT
        }
        // 이 기기의 서버(루프백)로 가면 망이 없어도 닿는다. 망은 있는데 인터넷이 안 되는 경우(사설망 서버, 캡티브 포털)는 판정하지
        // 않는다 — 기본 네트워크가 아예 없을 때만이다.
        val onDevice = route.pipeline?.let { it.relayHost in LOOPBACK } ?: (route.stt?.destination == SttDestinationView.ThisDevice)
        return if (!onDevice && online() == false) Notice.OFFLINE else null
    }

    /**
     * 위 줄의 전송 표시(D-75 「네트워크 표시」): 통합 처리면 릴레이 호스트, 단계별이면 STT 목적지(호스트 또는 회사 이름). 판정은
     * `PipelineDisclosure`·`SttDisclosure` 그대로다 — 여기서 다시 하지 않는다. 클라우드 업스트림은 연결 확인 없이 알 수 없으므로
     * 릴레이에는 구름을 붙이지 않는다(자세한 것은 릴레이 화면).
     */
    private fun sendTo(route: Route): SendTo? {
        route.pipeline?.let { return SendTo(it.relayHost, cloud = false) }
        val d = route.stt ?: return null
        return when (val dest = d.destination) {
            is SttDestinationView.Cloud -> SendTo(dest.vendor, cloud = true)
            SttDestinationView.ThisDevice -> SendTo(d.host ?: "localhost", cloud = false)
            SttDestinationView.OwnServer -> SendTo(d.host ?: d.provider, cloud = false)
        }
    }

    /** 통합 처리면 [pipeline](릴레이), 아니면 [stt](원격 STT). 둘 다 없으면 받아쓸 STT 가 없다. */
    private class Route(val pipeline: PipelineDisclosureView?, val stt: SttDisclosureView?)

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

    /** 열린 띠 하나. */
    private class Strip(
        val utteranceId: String,
        val draft: PreviewDraft,
        val field: FieldKey,
        val target: InputTarget,
        val pressEnter: Boolean,
        val openedAt: Long,
    )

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

        private val LOOPBACK = setOf("localhost", "127.0.0.1", "::1", "[::1]")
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

/** 키보드에 보이는 한 줄 알림. 문구는 화면이 코드로 고른다. [openNetwork] 는 「설정 열기」(시스템 네트워크 설정)다. */
enum class Notice(val openApp: Boolean = false, val openNetwork: Boolean = false) {
    PASSWORD,
    MIC_PERMISSION(openApp = true),
    CORE_UNAVAILABLE(openApp = true),
    NO_STT(openApp = true),
    NO_LOCAL_STT,

    /** 기본 네트워크가 없다. 대기 화면의 경고일 뿐 막지 않는다. */
    OFFLINE(openNetwork = true),
    VAD_FAILED,
    BUSY,
    MIC_FAILED,
    EMPTY,
    STT_TIMEOUT,
    STT_UNAVAILABLE,
    STT_AUTH(openApp = true),
    STT_FAILED,
    RELAY_UNREACHABLE,

    /** 릴레이 계정의 이번 달 한도를 넘어 릴레이 없이 처리했다. 무엇인지와 풀리는 날은 [KeyboardUi.limit] 다. */
    RELAY_LIMIT,

    /** 같은 까닭으로 받아쓰지 못했다. */
    RELAY_LIMIT_FAILED,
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

        /**
         * 실패한 결과의 알림. 통합 처리 발화가 릴레이에 닿지 않아(`relayOutcome` 이 `fallback_*`) 단계별로 다시 했는데도 실패했으면
         * 「릴레이에 닿지 않았다」(D-74 작업 F 「남은 것」), 아니면 STT 실패 코드로.
         */
        fun failed(sttFailure: String?, relayOutcome: String?): Notice =
            if (relayOutcome?.startsWith("fallback_") == true) RELAY_UNREACHABLE else sttFailed(sttFailure)

        fun sttFailed(code: String?): Notice = when (code) {
            "fallback_timeout" -> STT_TIMEOUT
            "fallback_unavailable" -> STT_UNAVAILABLE
            "fallback_auth" -> STT_AUTH
            else -> STT_FAILED
        }
    }
}

data class ChipUi(val profileId: String, val name: String, val source: ProfileChoiceSource)

/** 위 줄의 전송 표시: 보낼 곳(호스트, 또는 클라우드 회사 ID)과 내 하드웨어 밖인가. */
data class SendTo(val label: String, val cloud: Boolean)

data class ProfileItem(val id: String, val name: String)

data class PendingLine(val sameField: Boolean)

/** 미리보기 띠에 그릴 조각들. 조각의 글은 [PreviewSegment] 안의 `DictatedText` 라 `toString` 에 내용이 없다. */
data class PreviewUi(val segments: List<PreviewSegment>)

data class KeyboardUi(
    val phase: Phase = Phase.IDLE,
    val recordingSince: Long? = null,
    val level: Float = 0f,
    val handsFree: Boolean = false,
    val notice: Notice? = null,
    /** [Notice.RELAY_LIMIT] 과 [Notice.RELAY_LIMIT_FAILED] 가 보일 한도. */
    val limit: RelayLimit? = null,
    val passwordField: Boolean = false,
    /** 시크릿 칸: 위 줄에 「기록하지 않음」. */
    val incognito: Boolean = false,
    val profile: ChipUi? = null,
    val profiles: List<ProfileItem> = emptyList(),
    val pending: PendingLine? = null,
    /** 있으면 마이크 자리에 미리보기 띠를 그린다. */
    val preview: PreviewUi? = null,
    val sendTo: SendTo? = null,
    /** 대기 화면에서 처음부터 보일 받아쓸 수 없는 까닭(마이크 권한, STT 없음, 연결 없음). 있으면 마이크가 흐리다. */
    val unready: Notice? = null,
)
