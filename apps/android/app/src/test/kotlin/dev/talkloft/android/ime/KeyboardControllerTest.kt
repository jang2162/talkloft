package dev.talkloft.android.ime

import android.text.InputType
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import dev.talkloft.android.bridge.FakeResult
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.android.bridge.RelayLimit
import dev.talkloft.ffi.InsertMode
import dev.talkloft.ffi.ProfileChoiceSource
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 키보드 상태 기계(D-75 「녹음 흐름」의 그림의 모든 화살표), hybrid 판정(시각 주입), 입력(띄어쓰기·`press_enter`·
 * `report_insert`·「입력하지 못한 받아쓰기」, D-78). 가짜 파사드·가짜 입력 칸·가짜 마이크로 JVM 에서 돈다.
 */
class KeyboardControllerTest {

    private class FakeInput(var before: String? = "", var accept: Boolean = true) : InputTarget {
        val committed = mutableListOf<String>()
        val keys = mutableListOf<Int>()
        val actions = mutableListOf<Int>()

        /** 지금 선택된 글. 넣을 때 접혀야 한다. */
        var selection: String? = null

        /** 거짓이면 선택 끝을 알 수 없는 앱이다. */
        var collapsible = true
        var selectionReads = 0

        /** 일어난 순서: `collapse`, `commit`. */
        val events = mutableListOf<String>()
        override fun textBeforeCursor(n: Int): String? = before
        override fun selectedText(): CharSequence? {
            selectionReads++
            return selection
        }
        override fun collapseSelection(): Boolean {
            if (selection.isNullOrEmpty()) return true
            if (!collapsible) return false
            events += "collapse"
            selection = null
            return true
        }
        override fun commitText(text: String): Boolean {
            // 선택이 남아 있으면 commitText 가 그것을 대체한다 — 시험은 그런 일이 없었는지 본다.
            check(selection.isNullOrEmpty()) { "commitText would replace the selection" }
            if (accept) {
                committed += text
                events += "commit"
            }
            return accept
        }
        override fun performEditorAction(action: Int): Boolean {
            actions += action
            return true
        }
        override fun sendKey(keyCode: Int): Boolean {
            keys += keyCode
            return true
        }
    }

    private class FakeCapture(var opens: Boolean = true) : AudioCapture {
        var onPcm: ((ByteArray, Int) -> Unit)? = null
        var starts = 0
        var stops = 0
        override fun start(onPcm: (ByteArray, Int) -> Unit): Boolean {
            starts++
            if (opens) this.onPcm = onPcm
            return opens
        }
        override fun stop() {
            stops++
            onPcm = null
        }
    }

    /**
     * [stt] 면 기기 설정에 원격 STT(사설망의 내 서버)를 둔다 — 실제 core 처럼 전송 표시가 있고 대기 화면이 준비된 상태다.
     * [online] 은 기본 네트워크가 있는가(`null` 은 모름).
     */
    private class Rig(scope: TestScope, permission: Boolean = true, core: Boolean = true, stt: Boolean = true, online: Boolean? = null) {
        var clock = 1_000L
        val talkloft = FakeTalkloft().apply { sttReady = true }
        val capture = FakeCapture()
        val haptics = mutableListOf<Long>()
        var granted = permission
        var network = online
        var coreReads = 0
        val controller = KeyboardController(
            scope = scope,
            core = {
                coreReads++
                if (core) talkloft else null
            },
            capture = capture,
            micPermission = { granted },
            now = { clock },
            haptic = { haptics += clock },
            online = { network },
        )

        init {
            if (stt) runBlocking { useOwnServer(talkloft, "http://100.64.0.10:8080/v1") }
        }
        val chat = FieldInfo("org.example.chat", 1, InputType.TYPE_CLASS_TEXT, EditorInfo.IME_ACTION_SEND)
        val input = FakeInput()

        fun open(field: FieldInfo = chat, target: InputTarget = input) = controller.onFieldStarted(field, target)
        val ui get() = controller.ui.value
    }

    private fun TestScope.rig(permission: Boolean = true, core: Boolean = true, stt: Boolean = true, online: Boolean? = null) =
        Rig(this, permission, core, stt, online)

    /** 짧게 탭: 시작하고(핸즈프리), 다시 탭하면 끝. */
    private fun TestScope.tap(r: Rig) {
        r.controller.micDown()
        runCurrent()
        r.clock += 100
        r.controller.micUp()
        runCurrent()
    }

    // --- 시작할 때 막는 것 ---

    @Test
    fun aPasswordFieldBlocksTheMicAndNeverStarts() = runTest {
        val r = rig()
        r.open(r.chat.copy(inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD))
        assertTrue(r.ui.passwordField)
        tap(r)
        assertEquals(Notice.PASSWORD, r.ui.notice)
        assertEquals(Phase.IDLE, r.ui.phase)
        assertNull(r.talkloft.lastDictation)
        assertEquals(0, r.capture.starts)
    }

    @Test
    fun noMicPermissionAsksToOpenTheApp() = runTest {
        val r = rig(permission = false)
        r.open()
        tap(r)
        assertEquals(Notice.MIC_PERMISSION, r.ui.notice)
        assertTrue(r.ui.notice!!.openApp)
        assertNull(r.talkloft.lastDictation)
    }

    @Test
    fun noCoreIsCoreUnavailable() = runTest {
        val r = rig(core = false)
        r.open()
        tap(r)
        assertEquals(Notice.CORE_UNAVAILABLE, r.ui.notice)
    }

    @Test
    fun notReadyReasonsBecomeNotices() = runTest {
        val r = rig()
        r.open()
        r.talkloft.sttReady = false
        tap(r)
        assertEquals(Notice.NO_STT, r.ui.notice)
        assertEquals(Phase.IDLE, r.ui.phase)
        r.talkloft.sttReady = true
        for ((reason, notice) in listOf("no_local_stt" to Notice.NO_LOCAL_STT, "vad_failed" to Notice.VAD_FAILED)) {
            r.talkloft.startFailure = TalkloftException.NotReady(reason)
            tap(r)
            assertEquals(notice, r.ui.notice)
            assertEquals(Phase.IDLE, r.ui.phase)
        }
        assertEquals(0, r.capture.starts)
    }

    // --- 대기 화면에서 미리 보이는 것(녹음 전에 알기) ---

    /**
     * 받아쓸 STT 가 없으면 누르기 전부터 대기 화면이 그 까닭을 갖는다 — 끝까지 말한 뒤에야 알면 오디오를 보관하지 않으므로 다시
     * 말해야 한다. 알림(누른 결과)과는 따로 들고, 「앱 열기」가 붙는다.
     */
    @Test
    fun noSttIsKnownBeforeRecording() = runTest {
        val r = rig(stt = false)
        r.open()
        assertEquals(Notice.NO_STT, r.ui.unready)
        assertTrue(r.ui.unready!!.openApp)
        assertNull(r.ui.notice)
        assertEquals(Phase.IDLE, r.ui.phase)
        useOwnServer(r.talkloft, "http://100.64.0.10:8080/v1")
        r.open()
        assertNull(r.ui.unready)
    }

    /** 그 프로필이 `stt.mode: local` 이면(이 휴대폰에는 이 기기 STT 가 없다) 시작이 낼 `no_local_stt` 와 같은 까닭이다. */
    @Test
    fun aLocalSttProfileIsKnownBeforeRecording() = runTest {
        val r = rig()
        r.talkloft.setProfileKey("default", "stt.mode", SettingValue.Text("local"))
        r.open()
        assertEquals(Notice.NO_LOCAL_STT, r.ui.unready)
    }

    /** 통합 처리 릴레이가 있으면 원격 STT 가 없어도 받아쓴다(D-74 작업 F) — 까닭이 없다. */
    @Test
    fun anIntegratedRelayIsEnoughWithoutRemoteStt() = runTest {
        val r = rig(stt = false)
        r.talkloft.connectRelay("home", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        r.talkloft.setSetting("pipeline.mode", SettingValue.Text("integrated"))
        r.open()
        assertNull(r.ui.unready)
    }

    /** 마이크 권한이 없으면 처음부터 그 까닭이고, 앱에서 권한을 준 뒤 키보드로 돌아오면(칸이 다시 열림) 풀린다. */
    @Test
    fun noMicPermissionIsKnownBeforeAndClearsWhenGranted() = runTest {
        val r = rig(permission = false)
        r.open()
        assertEquals(Notice.MIC_PERMISSION, r.ui.unready)
        assertTrue(r.ui.unready!!.openApp)
        r.granted = true
        r.open()
        assertNull(r.ui.unready)
    }

    /**
     * 연결이 없으면 경고만 한다: 「설정 열기」가 붙은 까닭을 보이지만 누르면 그대로 받아쓴다(판정이 틀려 받아쓰기를 막지 않게).
     * 녹음하는 동안에는 까닭을 들고 있지 않고, 연결이 돌아오면 다시 셈해 풀린다.
     */
    @Test
    fun offlineIsAWarningThatDoesNotBlock() = runTest {
        val r = rig(online = false)
        r.open()
        assertEquals(Notice.OFFLINE, r.ui.unready)
        assertTrue(r.ui.unready!!.openNetwork)
        r.controller.micDown()
        runCurrent()
        assertEquals(Phase.LISTENING, r.ui.phase)
        assertEquals(1, r.capture.starts)
        assertNull(r.ui.unready)
        r.controller.cancel()
        assertEquals(Notice.OFFLINE, r.ui.unready)
        r.network = true
        r.controller.onNetworkChanged()
        assertNull(r.ui.unready)
    }

    /**
     * 키보드가 내려가 있으면 네트워크가 바뀌어도 아무것도 하지 않는다(코어를 읽지도 않는다) — 다음에 열릴 때 센다. 내려간 동안의
     * 콜백은 기기에서 자주 온다(와이파이·모바일 전환).
     */
    @Test
    fun networkChangesWhileHiddenAreIgnoredUntilTheNextOpen() = runTest {
        val r = rig(online = true)
        r.open()
        assertNull(r.ui.unready)
        r.controller.onFieldFinished()
        val reads = r.coreReads
        r.network = false
        r.controller.onNetworkChanged()
        assertEquals(reads, r.coreReads)
        assertNull(r.ui.unready)
        r.open()
        assertEquals(Notice.OFFLINE, r.ui.unready)
    }

    /** 연결을 모르면(`null`) 경고하지 않고, 받아쓰기가 이 기기의 서버로 가면 연결이 없어도 경고하지 않는다. */
    @Test
    fun offlineIsNotClaimedWhenUnknownOrOnThisDevice() = runTest {
        val unknown = rig(online = null)
        unknown.open()
        assertNull(unknown.ui.unready)
        val onDevice = rig(stt = false, online = false)
        useOwnServer(onDevice.talkloft, "http://127.0.0.1:8080/v1")
        onDevice.open()
        assertNull(onDevice.ui.unready)
    }

    /** STT 가 없음은 미리 알아도 누름을 따로 막지 않는다 — 시작이 늘 하던 대로 `no_stt` 로 막는다(D-75 「녹음 흐름」). */
    @Test
    fun aKnownReasonStillLetsTheStartDecide() = runTest {
        val r = rig(stt = false)
        r.open()
        r.talkloft.sttReady = false
        tap(r)
        assertEquals(Notice.NO_STT, r.ui.notice)
        assertEquals(Notice.NO_STT, r.ui.unready)
        assertEquals(0, r.capture.starts)
    }

    @Test
    fun aMicThatDoesNotOpenCancelsTheSession() = runTest {
        val r = rig()
        r.open()
        r.capture.opens = false
        tap(r)
        assertEquals(Notice.MIC_FAILED, r.ui.notice)
        assertTrue(r.talkloft.lastDictation!!.cancelled)
        assertEquals(Phase.IDLE, r.ui.phase)
    }

    @Test
    fun pressingWhileProcessingIsBusy() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        tap(r)
        tap(r) // 끝
        assertEquals(Phase.TRANSCRIBING, r.ui.phase)
        r.controller.micDown()
        assertEquals(Notice.BUSY, r.ui.notice)
        r.talkloft.processing!!.complete(Unit)
        runCurrent()
        assertEquals(Phase.IDLE, r.ui.phase)
    }

    // --- hybrid (D-75 사용자 결정 2, 데스크톱과 같은 0.5초·경계 포함) ---

    @Test
    fun aShortTapRecordsHandsFreeUntilTheNextTap() = runTest {
        val r = rig()
        r.open()
        r.controller.micDown()
        runCurrent()
        assertEquals(Phase.LISTENING, r.ui.phase)
        r.clock += KeyboardController.HOLD_MS - 1
        r.controller.micUp()
        runCurrent()
        assertEquals(Phase.LISTENING, r.ui.phase)
        assertTrue(r.ui.handsFree)
        r.talkloft.nextResult = FakeResult("안녕하세요")
        r.clock += 3_000
        r.controller.micDown()
        runCurrent()
        assertEquals(listOf("안녕하세요"), r.input.committed)
        assertEquals(Phase.IDLE, r.ui.phase)
        assertEquals(1, r.capture.starts)
        assertTrue(r.capture.stops >= 1)
        // 시작과 끝에 짧은 진동.
        assertEquals(2, r.haptics.size)
    }

    @Test
    fun holdingAtLeastHalfASecondStopsOnRelease() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("짧은 말")
        r.controller.micDown()
        runCurrent()
        r.clock += KeyboardController.HOLD_MS // 경계를 포함한다
        r.controller.micUp()
        runCurrent()
        assertEquals(listOf("짧은 말"), r.input.committed)
        assertEquals(Phase.IDLE, r.ui.phase)
    }

    @Test
    fun releasingBeforeTheSessionOpensIsJudgedWhenItOpens() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("늦게 열림")
        // 세션이 열리기 전(runCurrent 없이) 길게 누르고 뗐다.
        r.controller.micDown()
        r.clock += 800
        r.controller.micUp()
        assertEquals(Phase.STARTING, r.ui.phase)
        runCurrent()
        assertEquals(listOf("늦게 열림"), r.input.committed)

        // 짧게 뗐으면 열린 뒤 핸즈프리로 듣는다.
        r.controller.micDown()
        r.clock += 50
        r.controller.micUp()
        runCurrent()
        assertEquals(Phase.LISTENING, r.ui.phase)
        assertTrue(r.ui.handsFree)
    }

    @Test
    fun pcmGoesToTheSessionAndTheLevelToTheRing() = runTest {
        val r = rig()
        r.open()
        tap(r)
        r.capture.onPcm!!(ByteArray(640), 16_000)
        runCurrent()
        assertEquals(640L, r.talkloft.lastDictation!!.fedBytes)
        assertEquals(0.5f, r.ui.level)
        assertEquals(r.clock - 100, r.ui.recordingSince)
    }

    // --- 취소·키보드 내려감 ---

    @Test
    fun cancelWhileRecordingDropsTheAudio() = runTest {
        val r = rig()
        r.open()
        tap(r)
        r.controller.cancel()
        runCurrent()
        assertEquals(Phase.IDLE, r.ui.phase)
        assertTrue(r.talkloft.lastDictation!!.cancelled)
        assertEquals("cancelled", r.talkloft.utteranceStatus(r.talkloft.lastDictation!!.utteranceId))
        assertNull(r.capture.onPcm)
        assertTrue(r.input.committed.isEmpty())
    }

    @Test
    fun theKeyboardGoingDownWhileRecordingCancels() = runTest {
        val r = rig()
        r.open()
        tap(r)
        r.controller.onFieldFinished()
        runCurrent()
        assertTrue(r.talkloft.lastDictation!!.cancelled)
        assertEquals(Phase.IDLE, r.ui.phase)
    }

    @Test
    fun theKeyboardGoingDownWhileStartingCancelsTheSessionWhenItOpens() = runTest {
        val r = rig()
        r.open()
        r.controller.micDown()
        r.controller.onFieldFinished()
        runCurrent()
        assertTrue(r.talkloft.lastDictation!!.cancelled)
        assertEquals(0, r.capture.starts)
        assertEquals(Phase.IDLE, r.ui.phase)
    }

    /** D-78 결정 6: 처리 중 키보드가 내려가면 넣지 않고 FAILED → 다음에 같은 칸이면 「넣기」 → INSERTED. */
    @Test
    fun aResultAfterTheKeyboardWentDownIsInsertedLaterInTheSameField() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        r.talkloft.nextResult = FakeResult("나중에 넣을 글")
        tap(r)
        tap(r)
        r.controller.onFieldFinished()
        r.talkloft.processing!!.complete(Unit)
        runCurrent()
        val id = r.talkloft.lastDictation!!.utteranceId
        assertTrue(r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))

        r.open()
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.controller.insertPending()
        runCurrent()
        assertEquals(listOf("나중에 넣을 글"), r.input.committed)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
        assertNull(r.ui.pending)
    }

    /**
     * 처리 중 내려갔다가 결과 전에 같은 칸·같은 연결로 다시 올라와도 자동으로 넣지 않는다(D-75 「녹음 흐름」, D-78 결정 6).
     * 숨겼다 다시 띄운 IME 는 같은 currentInputConnection 을 받을 수 있다(리뷰 지적 1).
     */
    @Test
    fun goingDownWhileProcessingNeverAutoInsertsEvenIfTheSameConnectionComesBack() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        r.talkloft.nextResult = FakeResult("내려갔다 올라옴")
        tap(r)
        tap(r)
        r.controller.onFieldFinished()
        r.open() // 같은 FieldInfo, 같은 InputTarget
        r.talkloft.processing!!.complete(Unit)
        runCurrent()
        val id = r.talkloft.lastDictation!!.utteranceId
        assertTrue(r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.controller.insertPending()
        runCurrent()
        assertEquals(listOf("내려갔다 올라옴"), r.input.committed)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
    }

    /** 멈춘 뒤 늦게 온 덩이가 닫힌 세션에서 TalkloftException 이 아닌 예외를 내도 녹음 스레드로 새지 않는다(리뷰 nit). */
    @Test
    fun aFeedThrowingAnyExceptionDoesNotEscapeTheMicThread() = runTest {
        val r = rig()
        r.open()
        tap(r)
        val onPcm = r.capture.onPcm!!
        r.controller.cancel()
        runCurrent()
        onPcm(ByteArray(3), 16_000) // 홀수 바이트: 가짜는 TalkloftException
        r.talkloft.lastDictation!!.throwOnFeed = IllegalStateException("closed")
        onPcm(ByteArray(2), 16_000)
    }

    @Test
    fun aPendingResultInAnotherFieldOnlyOffersHistoryAndShowsOnce() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        r.talkloft.nextResult = FakeResult("다른 칸")
        tap(r)
        tap(r)
        r.controller.onFieldFinished()
        r.talkloft.processing!!.complete(Unit)
        runCurrent()

        val other = r.chat.copy(fieldId = 2)
        r.open(other)
        assertEquals(PendingLine(sameField = false), r.ui.pending)
        // 다른 칸에서는 넣지 않는다.
        r.controller.insertPending()
        assertTrue(r.input.committed.isEmpty())
        // 한 번 보인 뒤 다시 열면 치운다.
        r.controller.onFieldFinished()
        r.open()
        assertNull(r.ui.pending)
    }

    @Test
    fun aNewConnectionToTheSameFieldIsNotTheSameTarget() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        r.talkloft.nextResult = FakeResult("연결이 바뀜")
        tap(r)
        tap(r)
        val fresh = FakeInput()
        r.open(r.chat, fresh)
        r.talkloft.processing!!.complete(Unit)
        runCurrent()
        assertTrue(fresh.committed.isEmpty() && r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(r.talkloft.lastDictation!!.utteranceId))
        // 같은 칸이라 「넣기」는 새 연결로 넣는다.
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.controller.insertPending()
        runCurrent()
        assertEquals(listOf("연결이 바뀜"), fresh.committed)
    }

    // --- 입력 ---

    @Test
    fun commitTextFailingReportsFailedAndOffersInsert() = runTest {
        val r = rig()
        r.open()
        r.input.accept = false
        r.talkloft.nextResult = FakeResult("못 넣음")
        tap(r)
        tap(r)
        val id = r.talkloft.lastDictation!!.utteranceId
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(Notice.INSERT_FAILED, r.ui.notice)
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.input.accept = true
        r.controller.insertPending()
        runCurrent()
        assertEquals(listOf("못 넣음"), r.input.committed)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
    }

    @Test
    fun aSuccessfulInsertReportsInserted() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("입력함")
        tap(r)
        tap(r)
        assertEquals("inserted", r.talkloft.utteranceStatus(r.talkloft.lastDictation!!.utteranceId))
    }

    @Test
    fun aSpaceIsAddedOnlyAfterAWordAndNeverReachesTheRecord() = runTest {
        val r = rig()
        r.open()
        val cases = listOf(
            "hello" to " 다음 문장",
            "hello " to "다음 문장",
            "끝." to "다음 문장",
            null to "다음 문장",
        )
        for ((before, expected) in cases) {
            r.input.before = before
            r.talkloft.nextResult = FakeResult("다음 문장")
            tap(r)
            tap(r)
            assertEquals("before=$before", expected, r.input.committed.last())
        }
    }

    @Test
    fun pressEnterSendsTheFieldActionAfterInserting() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("보낼 글", pressEnter = true)
        tap(r)
        tap(r)
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), r.input.actions)

        // 동작이 없는 칸은 줄바꿈 키.
        val memo = FieldInfo("org.example.memo", 3, InputType.TYPE_CLASS_TEXT, EditorInfo.IME_FLAG_NO_ENTER_ACTION)
        val memoInput = FakeInput()
        r.open(memo, memoInput)
        r.talkloft.nextResult = FakeResult("메모", pressEnter = true)
        tap(r)
        tap(r)
        assertEquals(listOf(KeyEvent.KEYCODE_ENTER), memoInput.keys)

        // press_enter 가 거짓이면 보내지 않는다. 넣지 못했으면 보내지 않는다.
        r.talkloft.nextResult = FakeResult("메모", pressEnter = false)
        tap(r)
        tap(r)
        memoInput.accept = false
        r.talkloft.nextResult = FakeResult("메모", pressEnter = true)
        tap(r)
        tap(r)
        assertEquals(listOf(KeyEvent.KEYCODE_ENTER), memoInput.keys)
    }

    // --- 미리보기 띠(D-75 사용자 결정 3, 작업 C) ---

    private val strip = listOf("내일 회의는 10시로 옮기자." to "내일 회의는 열 시로 옮기자", "자료 보내 줘." to "자료 보내 줘.")

    /** 띠를 여는 결과 하나까지(Rust 가 미리보기로 정한 결과). */
    private fun TestScope.openStrip(r: Rig, pressEnter: Boolean = false): String {
        r.open()
        r.talkloft.nextResult = FakeResult(
            "내일 회의는 10시로 옮기자. 자료 보내 줘.",
            insertMode = InsertMode.PREVIEW,
            pressEnter = pressEnter,
            preview = strip,
        )
        tap(r)
        tap(r)
        return r.talkloft.lastDictation!!.utteranceId
    }

    @Test
    fun aPreviewResultOpensTheStripInsteadOfInserting() = runTest {
        val r = rig()
        val id = openStrip(r)
        assertTrue(r.input.committed.isEmpty())
        assertEquals(Phase.IDLE, r.ui.phase)
        val segments = r.ui.preview!!.segments
        assertEquals(listOf("내일 회의는 10시로 옮기자.", "자료 보내 줘."), segments.map { it.text.expose() })
        assertEquals(listOf(true, false), segments.map { it.revertible })
        assertEquals("insert_unconfirmed", r.talkloft.utteranceStatus(id))
        // 띠가 열린 동안 마이크는 받아쓰지 않는다.
        r.controller.micDown()
        runCurrent()
        assertEquals(id, r.talkloft.lastDictation!!.utteranceId)
        assertEquals(Phase.IDLE, r.ui.phase)
        // 화면 상태를 찍어도 글이 나오지 않는다.
        assertFalse(r.ui.toString().contains("회의"))
    }

    @Test
    fun aSegmentTogglesAndInsertReportsInsertedWithTheEdits() = runTest {
        val r = rig()
        val id = openStrip(r, pressEnter = true)
        r.clock += 2_000
        r.controller.previewToggle(0)
        assertTrue(r.ui.preview!!.segments[0].reverted)
        assertEquals("내일 회의는 열 시로 옮기자", r.ui.preview!!.segments[0].text.expose())
        r.controller.previewToggle(1) // 원문과 같은 조각은 바뀌지 않는다.
        assertFalse(r.ui.preview!!.segments[1].reverted)
        r.controller.previewInsert()
        runCurrent()
        assertEquals(listOf("내일 회의는 열 시로 옮기자 자료 보내 줘."), r.input.committed)
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), r.input.actions)
        assertNull(r.ui.preview)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
        val record = r.talkloft.previewRecord(id)!!
        // 띠는 둘째 탭을 누른 때 열렸고, 탭의 뗌(100 ms)과 기다린 2초 뒤에 닫혔다.
        assertEquals(2_100L, record.previewMs)
        assertEquals(1, record.editCount)
        assertEquals("내일 회의는 열 시로 옮기자 자료 보내 줘.", record.correctedText)
        assertTrue(r.talkloft.lastPreview!!.closed)
    }

    @Test
    fun discardingTheStripInsertsNothingAndKeepsTheRecordAsCancelled() = runTest {
        val r = rig()
        val id = openStrip(r)
        r.controller.previewDiscard()
        runCurrent()
        assertTrue(r.input.committed.isEmpty())
        assertNull(r.ui.preview)
        assertNull(r.ui.pending)
        assertEquals("cancelled", r.talkloft.utteranceStatus(id))
        assertEquals(0, r.talkloft.previewRecord(id)!!.editCount)
        assertTrue(r.talkloft.lastPreview!!.closed)
        // 띠가 닫히면 다시 받아쓴다.
        r.talkloft.nextResult = FakeResult("다음")
        tap(r)
        tap(r)
        assertEquals(listOf("다음"), r.input.committed)
    }

    /** 띠가 열린 채 키보드가 내려가면 자동으로 넣지 않고 FAILED, 같은 칸에서 「넣기」로 띠의 결과를 넣는다(작업 B 와 같은 규칙). */
    @Test
    fun theKeyboardGoingDownWithTheStripOpenFailsAndOffersTheStripResultLater() = runTest {
        val r = rig()
        val id = openStrip(r)
        r.controller.previewToggle(0)
        r.controller.onFieldFinished()
        runCurrent()
        assertNull(r.ui.preview)
        assertTrue(r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(1, r.talkloft.previewRecord(id)!!.editCount)
        assertTrue(r.talkloft.lastPreview!!.closed)

        r.open()
        assertNull(r.ui.preview)
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.controller.insertPending()
        runCurrent()
        assertEquals(listOf("내일 회의는 열 시로 옮기자 자료 보내 줘."), r.input.committed)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
    }

    @Test
    fun anotherFieldStartingWhileTheStripIsOpenFailsTheStrip() = runTest {
        val r = rig()
        val id = openStrip(r)
        r.open(r.chat.copy(fieldId = 2))
        runCurrent()
        assertNull(r.ui.preview)
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(PendingLine(sameField = false), r.ui.pending)
        // 같은 칸·같은 연결의 재시작은 띠를 그대로 둔다.
        val second = rig()
        openStrip(second)
        second.open()
        assertTrue(second.ui.preview != null)
    }

    @Test
    fun aPreviewResultAfterTheKeyboardWentDownIsNeverShown() = runTest {
        val r = rig()
        r.open()
        r.talkloft.processing = CompletableDeferred()
        r.talkloft.nextResult = FakeResult("띠 결과", insertMode = InsertMode.PREVIEW, preview = listOf("띠 결과" to "띠 결과"))
        tap(r)
        tap(r)
        r.controller.onFieldFinished()
        r.open()
        r.talkloft.processing!!.complete(Unit)
        runCurrent()
        val id = r.talkloft.lastDictation!!.utteranceId
        assertNull(r.ui.preview)
        assertTrue(r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertTrue(r.talkloft.lastPreview!!.closed)
        assertEquals(PendingLine(sameField = true), r.ui.pending)
    }

    @Test
    fun aStripInsertThatFailsReportsFailedAndOffersInsert() = runTest {
        val r = rig()
        val id = openStrip(r)
        r.input.accept = false
        r.controller.previewInsert()
        runCurrent()
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(Notice.INSERT_FAILED, r.ui.notice)
        assertEquals(PendingLine(sameField = true), r.ui.pending)
        r.input.accept = true
        r.controller.insertPending()
        runCurrent()
        assertEquals("inserted", r.talkloft.utteranceStatus(id))
    }

    /**
     * 띠가 열린 동안 ↵ 는 「넣기」 단추와 똑같다(D-85). 칸의 편집기 동작(메신저의 「보내기」)은 보내지 않는다 — 보내면 받아쓴 글
     * 대신 칸의 기존 글이 전송된다. 띠가 닫힌 뒤의 ↵ 는 다시 칸의 엔터다.
     */
    @Test
    fun enterWhileTheStripIsOpenInsertsLikeTheInsertButton() = runTest {
        val byButton = rig()
        openStrip(byButton)
        byButton.controller.previewInsert()
        runCurrent()

        val r = rig()
        val id = openStrip(r)
        r.controller.enter()
        runCurrent()
        assertEquals(byButton.input.committed, r.input.committed)
        assertTrue(r.input.actions.isEmpty())
        assertTrue(r.input.keys.isEmpty())
        assertNull(r.ui.preview)
        assertEquals("inserted", r.talkloft.utteranceStatus(id))

        r.controller.enter()
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), r.input.actions)
    }

    /** `press_enter` 가 켜진 프로필도 넣기 단추와 같다: 넣은 뒤 칸의 동작이 한 번(↵ 몫이 더해지지 않는다). */
    @Test
    fun enterWhileTheStripIsOpenSendsOnlyWhatPressEnterSends() = runTest {
        val byButton = rig()
        openStrip(byButton, pressEnter = true)
        byButton.controller.previewInsert()
        runCurrent()

        val r = rig()
        openStrip(r, pressEnter = true)
        r.controller.enter()
        runCurrent()
        assertEquals(byButton.input.committed, r.input.committed)
        assertEquals(byButton.input.actions, r.input.actions)
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), r.input.actions)
    }

    /** 화면 읽기의 두 번 탭(`micClick`)은 짧은 탭과 같다: 시작하면 핸즈프리, 다시 누르면 끝. */
    @Test
    fun aMicClickIsAShortTap() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("두 번 탭")
        r.controller.micClick()
        runCurrent()
        assertEquals(Phase.LISTENING, r.ui.phase)
        assertTrue(r.ui.handsFree)
        r.controller.micClick()
        runCurrent()
        assertEquals(Phase.IDLE, r.ui.phase)
        assertEquals(listOf("두 번 탭"), r.input.committed)
    }

    @Test
    fun autoResultsWithoutAStripAreInsertedDirectly() = runTest {
        // 띠를 열지는 Rust 가 정한다. 띠가 실려 오지 않으면 모드가 무엇이든 바로 넣는다.
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult("바로", insertMode = InsertMode.PREVIEW)
        tap(r)
        tap(r)
        assertEquals(listOf("바로"), r.input.committed)
        assertNull(r.ui.preview)
    }

    // --- 선택 텍스트(D-75 사용자 결정 4, 작업 C) ---

    @Test
    fun theSelectionIsReadOnceAtStartAndGoesToTheSessionAsContext() = runTest {
        val r = rig()
        r.open()
        r.input.selection = "고칠 문단"
        r.talkloft.nextResult = FakeResult("정리한 내용")
        tap(r)
        assertEquals(1, r.input.selectionReads)
        assertEquals("고칠 문단", r.talkloft.lastDictation!!.request.selection.toString())
        assertFalse(r.talkloft.lastDictation!!.request.toString().contains("고칠"))
        tap(r)
        // 넣기 전에 선택을 끝으로 접는다 — 선택은 그대로 두고 그 뒤에 넣는다.
        assertEquals(listOf("collapse", "commit"), r.input.events)
        assertEquals(listOf("정리한 내용"), r.input.committed)
        assertEquals(1, r.input.selectionReads)
    }

    @Test
    fun noSelectionSendsNoContext() = runTest {
        val r = rig()
        r.open()
        r.input.selection = ""
        tap(r)
        assertNull(r.talkloft.lastDictation!!.request.selection)
    }

    @Test
    fun aSelectionThatCannotBeCollapsedIsNotReplaced() = runTest {
        val r = rig()
        r.open()
        r.input.selection = "지우면 안 되는 글"
        r.input.collapsible = false
        r.talkloft.nextResult = FakeResult("결과")
        tap(r)
        tap(r)
        val id = r.talkloft.lastDictation!!.utteranceId
        assertTrue(r.input.committed.isEmpty())
        assertEquals("insert_failed", r.talkloft.utteranceStatus(id))
        assertEquals(Notice.INSERT_FAILED, r.ui.notice)
    }

    @Test
    fun aPasswordFieldNeverReadsTheSelection() = runTest {
        val r = rig()
        r.input.selection = "비밀"
        r.open(r.chat.copy(inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD))
        tap(r)
        assertEquals(0, r.input.selectionReads)
    }

    @Test
    fun emptyAndFailedResultsBecomeNotices() = runTest {
        val r = rig()
        r.open()
        tap(r)
        tap(r)
        assertEquals(Notice.EMPTY, r.ui.notice)
        for ((code, notice) in listOf(
            "fallback_timeout" to Notice.STT_TIMEOUT,
            "fallback_unavailable" to Notice.STT_UNAVAILABLE,
            "fallback_auth" to Notice.STT_AUTH,
            "fallback_no_provider" to Notice.STT_FAILED,
        )) {
            r.talkloft.nextResult = FakeResult(null, sttFailure = code)
            tap(r)
            tap(r)
            assertEquals(code, notice, r.ui.notice)
        }
        assertTrue(r.input.committed.isEmpty())
    }

    /** D-74 작업 F 「남은 것」: 통합 처리 발화가 릴레이에 닿지 않아 단계별로 다시 했는데도 실패하면 「릴레이에 닿지 않았다」. */
    @Test
    fun aFailedRelayFallbackSaysTheRelayWasUnreachable() = runTest {
        val r = rig()
        r.open()
        r.talkloft.nextResult = FakeResult(null, sttFailure = "fallback_timeout", relayOutcome = "fallback_unavailable")
        tap(r)
        tap(r)
        assertEquals(Notice.RELAY_UNREACHABLE, r.ui.notice)
        r.talkloft.nextResult = FakeResult(null, sttFailure = "fallback_timeout", relayOutcome = "ok")
        tap(r)
        tap(r)
        assertEquals(Notice.STT_TIMEOUT, r.ui.notice)
    }

    /** 릴레이 한도(D-99): 들어간 받아쓰기는 Rust 가 알리라고 한 것만, 받아쓰지 못한 것은 다른 까닭보다 먼저 보인다. */
    @Test
    fun aUsedUpRelayLimitIsShownWithTheLimit() = runTest {
        val r = rig()
        r.open()
        val limit = RelayLimit(tokens = false, resetsAtMs = 1_798_761_600_000)
        r.talkloft.nextResult = FakeResult("하나", relayOutcome = "fallback_unavailable", relayLimit = limit)
        tap(r)
        tap(r)
        assertEquals(Notice.RELAY_LIMIT to limit, r.ui.notice to r.ui.limit)
        r.talkloft.nextResult = FakeResult("둘", relayOutcome = "fallback_unavailable")
        tap(r)
        tap(r)
        assertEquals(null, r.ui.notice)
        r.talkloft.nextResult =
            FakeResult(null, sttFailure = "fallback_unavailable", relayOutcome = "fallback_unavailable", relayLimit = limit)
        tap(r)
        tap(r)
        assertEquals(Notice.RELAY_LIMIT_FAILED to limit, r.ui.notice to r.ui.limit)
    }

    /** 위 줄의 전송 표시(D-75 「네트워크 표시」): 단계별이면 STT 목적지(호스트·클라우드 회사), 통합 처리면 릴레이 호스트. */
    @Test
    fun theTopLineShowsWhereThisUtteranceGoes() = runTest {
        val r = rig(stt = false)
        r.open()
        assertEquals(null, r.ui.sendTo)
        val own = dev.talkloft.ffi.SettingValue.Map(
            listOf(
                dev.talkloft.ffi.SettingEntry("type", dev.talkloft.ffi.SettingValue.Text("openai_compatible")),
                dev.talkloft.ffi.SettingEntry("base_url", dev.talkloft.ffi.SettingValue.Text("http://100.64.0.10:8080/v1")),
                dev.talkloft.ffi.SettingEntry("model", dev.talkloft.ffi.SettingValue.Text("whisper")),
            ),
        )
        r.talkloft.setSetting("stt.providers.home", own)
        r.talkloft.setSetting("stt.remote", dev.talkloft.ffi.SettingValue.Text("home"))
        r.open()
        assertEquals(SendTo("100.64.0.10", cloud = false), r.ui.sendTo)
        r.talkloft.setSetting(
            "stt.providers.dg",
            dev.talkloft.ffi.SettingValue.Map(
                listOf(
                    dev.talkloft.ffi.SettingEntry("type", dev.talkloft.ffi.SettingValue.Text("deepgram")),
                    dev.talkloft.ffi.SettingEntry("api_key", dev.talkloft.ffi.SettingValue.Text("keychain:dg")),
                ),
            ),
        )
        r.talkloft.setSetting("stt.remote", dev.talkloft.ffi.SettingValue.Text("dg"))
        r.open()
        assertEquals(SendTo("deepgram", cloud = true), r.ui.sendTo)
        r.talkloft.connectRelay("home", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        r.talkloft.setSetting("pipeline.mode", dev.talkloft.ffi.SettingValue.Text("integrated"))
        r.open()
        assertEquals(SendTo("relay.example.ts.net", cloud = false), r.ui.sendTo)
    }

    // --- 시크릿 칸·프로필 칩 ---

    @Test
    fun anIncognitoFieldDictatesWithoutRecording() = runTest {
        val r = rig()
        r.open(r.chat.copy(imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
        assertTrue(r.ui.incognito)
        r.talkloft.nextResult = FakeResult("기록하지 않을 글")
        tap(r)
        tap(r)
        val d = r.talkloft.lastDictation!!
        assertFalse(d.request.recordHistory)
        assertEquals(listOf("기록하지 않을 글"), r.input.committed)
        assertNull(r.talkloft.utteranceStatus(d.utteranceId))
    }

    @Test
    fun theChipPicksAProfileForThisFieldOnly() = runTest {
        val r = rig()
        r.talkloft.addProfile("chat", "채팅")
        r.talkloft.setProfileKey("chat", "match.android_package", SettingValue.TextList(listOf("org.example.chat")))
        r.talkloft.addProfile("mail", "메일")
        r.open()
        assertEquals(ChipUi("chat", "채팅", ProfileChoiceSource.APP_MATCH), r.ui.profile)
        assertEquals(listOf("default", "chat", "mail"), r.ui.profiles.map { it.id })

        r.controller.chooseProfile("mail")
        assertEquals(ChipUi("mail", "메일", ProfileChoiceSource.CHIP), r.ui.profile)
        tap(r)
        assertEquals("mail", r.talkloft.lastDictation!!.request.profileId)
        r.controller.cancel()
        runCurrent()

        // 다른 칸에서는 칩이 없다.
        r.open(r.chat.copy(fieldId = 9))
        assertEquals(ProfileChoiceSource.APP_MATCH, r.ui.profile?.source)
        // 앱에 맞춰 고르기로 돌아간다.
        r.open()
        r.controller.chooseProfile(null)
        assertEquals("chat", r.ui.profile?.profileId)
        assertEquals("org.example.chat", r.talkloft.lastDictation!!.request.appPackage)
    }

    @Test
    fun keysGoToTheField() = runTest {
        val r = rig()
        r.open()
        r.controller.space()
        r.controller.backspace()
        r.controller.enter()
        assertEquals(listOf(" "), r.input.committed)
        assertEquals(listOf(KeyEvent.KEYCODE_DEL), r.input.keys)
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), r.input.actions)
    }
}

/** 기기 설정에 원격 STT 하나(OpenAI 호환 내 서버 [baseUrl])를 두고 그것을 쓴다. */
internal suspend fun useOwnServer(talkloft: FakeTalkloft, baseUrl: String) {
    talkloft.setSetting(
        "stt.providers.home",
        SettingValue.Map(
            listOf(
                dev.talkloft.ffi.SettingEntry("type", SettingValue.Text("openai_compatible")),
                dev.talkloft.ffi.SettingEntry("base_url", SettingValue.Text(baseUrl)),
                dev.talkloft.ffi.SettingEntry("model", SettingValue.Text("whisper")),
            ),
        ),
    )
    talkloft.setSetting("stt.remote", SettingValue.Text("home"))
}
