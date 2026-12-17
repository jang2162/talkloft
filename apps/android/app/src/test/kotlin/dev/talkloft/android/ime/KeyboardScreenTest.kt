package dev.talkloft.android.ime

import android.text.InputType
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.click
import androidx.compose.ui.test.down
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.up
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.bridge.FakeResult
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.ffi.InsertMode
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.lightColorScheme
import org.robolectric.annotation.GraphicsMode
import kotlin.math.abs
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.ui.platform.LocalView
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/**
 * 키보드 화면의 접근성(D-75 「키보드 모양」): 마이크와 아래 줄 키는 이름·버튼 역할·클릭 동작을 갖고(TalkBack 의 두 번 탭이 그
 * 클릭이다), 손가락이 닿는 자리는 보이는 키 전체다. 실제 컨트롤러에 가짜 파사드·입력 칸·마이크를 물려 돈다.
 */
@RunWith(AndroidJUnit4::class)
@Config(qualifiers = "ko")
class KeyboardScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private class Input : InputTarget {
        val committed = mutableListOf<String>()
        val keys = mutableListOf<Int>()
        val actions = mutableListOf<Int>()
        override fun textBeforeCursor(n: Int): String? = ""
        override fun selectedText(): CharSequence? = null
        override fun collapseSelection(): Boolean = true
        override fun commitText(text: String): Boolean {
            committed += text
            return true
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

    private class Capture : AudioCapture {
        override fun start(onPcm: (ByteArray, Int) -> Unit): Boolean = true
        override fun stop() {}
    }

    private val talkloft = FakeTalkloft().apply { sttReady = true }
    private val input = Input()
    private var switched = 0

    // 가짜 파사드는 멈추지 않으므로 컨트롤러의 코루틴이 그 자리에서 끝난다. 시각은 Compose 시험 시계를 따른다 — 손가락으로
    // 누른 시간(hybrid 0.5초 판정)을 그 시계로 민다.
    private var online: Boolean? = null
    private var view: View? = null
    private var openedApp = 0
    private var openedNetwork = 0
    private val controller = KeyboardController(
        scope = CoroutineScope(Dispatchers.Unconfined),
        core = { talkloft },
        capture = Capture(),
        micPermission = { true },
        now = { compose.mainClock.currentTime },
        online = { online },
    )

    /** [stt] 면 기기 설정에 원격 STT(사설망의 내 서버)를 둔다 — 대기 화면이 준비된 상태다. */
    private fun show(inputType: Int = InputType.TYPE_CLASS_TEXT, stt: Boolean = true, fontScale: Float = 1f) {
        if (stt) runBlocking { useOwnServer(talkloft, "http://100.64.0.10:8080/v1") }
        controller.onFieldStarted(FieldInfo("org.example.chat", 1, inputType, EditorInfo.IME_ACTION_SEND), input)
        compose.setContent {
            view = LocalView.current
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale)) {
                KeyboardScreen(
                    controller,
                    now = { 0L },
                    onSwitchKeyboard = { switched++ },
                    onOpenApp = { openedApp++ },
                    onOpenNetworkSettings = { openedNetwork++ },
                )
            }
        }
    }

    /** 마이크 단추(언어와 상관없이 모양 칸으로 찾는다). */
    private fun mic(): SemanticsNode = compose.onNode(SemanticsMatcher.keyIsDefined(MicLookKey) and isButton).fetchSemanticsNode()

    private fun button(name: String): SemanticsNodeInteraction =
        compose.onNode(hasContentDescription(name) and hasClickAction() and isButton)

    private val isButton = SemanticsMatcher("role Button") { it.config.getOrNull(SemanticsProperties.Role) == Role.Button }

    private fun clickLabel(node: SemanticsNode): String? = node.config.getOrNull(SemanticsActions.OnClick)?.label

    @Test
    fun bottomRowKeysAreNamedButtonsAScreenReaderCanPress() {
        show()
        button("키보드 바꾸기").performSemanticsAction(SemanticsActions.OnClick)
        button("띄어쓰기").performSemanticsAction(SemanticsActions.OnClick)
        button("지우기").performSemanticsAction(SemanticsActions.OnClick)
        button("엔터").performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(1, switched)
        assertEquals(listOf(" "), input.committed)
        assertEquals(listOf(KeyEvent.KEYCODE_DEL), input.keys)
        assertEquals(listOf(EditorInfo.IME_ACTION_SEND), input.actions)
    }

    @Test
    fun theMicIsAButtonWhoseClickIsATap() {
        show()
        talkloft.nextResult = FakeResult("받아쓴 글")
        val mic = button("받아쓰기")
        assertEquals("받아쓰기 시작", clickLabel(mic.fetchSemanticsNode()))
        mic.performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals(Phase.LISTENING, controller.ui.value.phase)
        assertTrue(controller.ui.value.handsFree)
        assertEquals("받아쓰기 끝내기", clickLabel(mic.fetchSemanticsNode()))
        // 녹음 중에만 보이는 취소도 이름 있는 단추다.
        button("받아쓰기 취소").assertExists()

        mic.performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals(Phase.IDLE, controller.ui.value.phase)
        assertEquals(listOf("받아쓴 글"), input.committed)
    }

    @Test
    fun aPasswordFieldMicIsADisabledButtonWithoutAClick() {
        show(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        val mic = compose.onNode(hasContentDescription("받아쓰기") and isButton).fetchSemanticsNode()
        assertNull(mic.config.getOrNull(SemanticsActions.OnClick))
        assertTrue(mic.config.contains(SemanticsProperties.Disabled))
        // 알림 줄은 나타날 때 읽힌다.
        val notice = compose.onNodeWithText("비밀번호 칸에서는 받아쓰지 않아요.").fetchSemanticsNode()
        assertEquals(LiveRegionMode.Polite, notice.config.getOrNull(SemanticsProperties.LiveRegion))
    }

    /** 상태 글은 바뀔 때 읽히지만(정중한 라이브 영역) 매초 바뀌는 지난 시간은 읽히지 않는다. */
    @Test
    fun theStatusIsAPoliteLiveRegionWithoutTheTicker() {
        show()
        controller.micClick()
        compose.waitForIdle()
        val status = compose.onNode(
            SemanticsMatcher("live region") { it.config.getOrNull(SemanticsProperties.LiveRegion) == LiveRegionMode.Polite },
        ).fetchSemanticsNode()
        assertEquals(listOf("듣는 중"), status.config.getOrNull(SemanticsProperties.ContentDescription))
        assertNull(status.config.getOrNull(SemanticsProperties.Text))
    }

    /** 쉬는 때의 안내 글은 라이브 영역이 아니다 — 받아쓰기가 끝날 때마다 안내가 다시 읽히지 않게. */
    @Test
    fun theIdleHintIsNotALiveRegion() {
        show()
        val hint = compose.onNode(hasContentDescription("누른 채 말하거나, 눌러서 시작하고 다시 눌러 끝내요")).fetchSemanticsNode()
        assertNull(hint.config.getOrNull(SemanticsProperties.LiveRegion))
    }

    /**
     * 손가락 hybrid(D-75 사용자 결정 2): 마이크의 `pointerInput` 이 컨트롤러의 누름·뗌을 부른다. 짧은 탭은 핸즈프리 녹음, 다시
     * 탭하면 끝. 0.5초 넘게 누르면 떼는 순간 끝나는 녹음이다.
     */
    @Test
    fun aFingerTapIsHandsFreeAndAHoldEndsOnRelease() {
        show()
        val mic = button("받아쓰기")
        talkloft.nextResult = FakeResult("탭")
        mic.performTouchInput { click(center) }
        compose.waitForIdle()
        assertEquals(Phase.LISTENING, controller.ui.value.phase)
        assertTrue(controller.ui.value.handsFree)
        mic.performTouchInput { click(center) }
        compose.waitForIdle()
        assertEquals(listOf("탭"), input.committed)

        talkloft.nextResult = FakeResult("누름")
        mic.performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(600)
        assertEquals(Phase.LISTENING, controller.ui.value.phase)
        assertFalse(controller.ui.value.handsFree)
        mic.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(Phase.IDLE, controller.ui.value.phase)
        assertEquals(listOf("탭", "누름"), input.committed)
    }

    /** 지우기를 누르고 있으면 0.4초 뒤 60 ms 마다 반복한다(화면 읽기의 클릭은 한 글자). */
    @Test
    fun holdingDeleteRepeats() {
        show()
        val delete = button("지우기")
        delete.performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(1_000)
        delete.performTouchInput { up() }
        compose.waitForIdle()
        // 누를 때 1, 0.4초 뒤부터 60 ms 마다: 1초면 열 번 남짓. 시계 경계에 기대지 않게 넉넉히 센다.
        assertTrue("deletes: ${input.keys.size}", input.keys.size >= 5)
        assertTrue(input.keys.all { it == KeyEvent.KEYCODE_DEL })
    }

    /** 띠가 열린 동안 ↵ 는 「넣기」라 화면 읽기에도 그 이름으로 읽힌다(D-85). */
    @Test
    fun enterIsNamedInsertWhileTheStripIsOpen() {
        talkloft.nextResult = FakeResult("띠 글", insertMode = InsertMode.PREVIEW, preview = listOf("띠 글" to "띠 글"))
        show()
        controller.micClick()
        controller.micClick()
        compose.waitForIdle()
        compose.onNode(hasContentDescription("엔터")).assertDoesNotExist()
        button("넣기").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals(listOf("띠 글"), input.committed)
        assertTrue(input.actions.isEmpty())
    }

    /**
     * 손가락이 닿는 자리는 보이는 키 전체다. 화면 읽기가 가리키는 자리(시맨틱 경계)는 키 높이 44 dp 이고 옆 키와의 틈은 바깥
     * 여백(3 dp + 3 dp)뿐이다 — 글자 둘레 여백(좌우 12 dp)이 경계 밖으로 빠지면 틈이 30 dp 가 된다. 손가락은 그 여백 안, 글자
     * 밖에 닿아도 눌린다. 넓은 키(띄어쓰기·키보드 바꾸기)로 잰다: Compose 는 48 dp 보다 좁은 터치 영역을 넓혀 주므로 ↵·⌫ 처럼
     * 좁은 키는 여백이 빠져도 가장자리가 눌린다.
     */
    @Test
    fun theTouchAreaIsTheWholeVisibleKey() {
        show()
        val switch = button("키보드 바꾸기")
        val space = button("띄어쓰기")
        val switchBounds = switch.fetchSemanticsNode().boundsInRoot
        val spaceBounds = space.fetchSemanticsNode().boundsInRoot
        with(compose.density) {
            assertEquals(44.dp.toPx(), spaceBounds.height, 0.5f)
            assertEquals(6.dp.toPx(), spaceBounds.left - switchBounds.right, 0.5f)
            switch.performTouchInput { click(Offset(2.dp.toPx(), centerY)) }
            space.performTouchInput { click(Offset(2.dp.toPx(), centerY)) }
            space.performTouchInput { click(Offset(width - 2.dp.toPx(), centerY)) }
        }
        compose.waitForIdle()
        assertEquals(1, switched)
        assertEquals(listOf(" ", " "), input.committed)
    }

    /**
     * 마이크 모양은 상태마다 다르다: 준비(마이크), 녹음(멈춤 모양과 음량 고리), 처리(점 셋). 화면 읽기는 녹음·처리를 상태 설명으로
     * 듣는다. 고리를 어디에 어떤 색으로 그리는지는 [theRingIsDrawnInsideTheCircleInAContrastingColor] 가 본다.
     */
    @Test
    fun theMicLooksDifferentInEachState() {
        talkloft.processing = CompletableDeferred()
        talkloft.nextResult = FakeResult("받아쓴 글")
        show()
        assertEquals(MicLook.READY, mic().config.getOrNull(MicLookKey))
        assertNull(mic().config.getOrNull(SemanticsProperties.StateDescription))
        controller.micClick()
        compose.waitForIdle()
        assertEquals(MicLook.RECORDING, mic().config.getOrNull(MicLookKey))
        assertEquals("녹음하는 중", mic().config.getOrNull(SemanticsProperties.StateDescription))
        controller.micClick()
        compose.waitForIdle()
        assertEquals(Phase.TRANSCRIBING, controller.ui.value.phase)
        assertEquals(MicLook.PROCESSING, mic().config.getOrNull(MicLookKey))
        assertEquals("처리하는 중", mic().config.getOrNull(SemanticsProperties.StateDescription))
        talkloft.processing!!.complete(Unit)
        compose.waitForIdle()
        assertEquals(MicLook.READY, mic().config.getOrNull(MicLookKey))
        assertEquals(listOf("받아쓴 글"), input.committed)
    }

    /**
     * 받아쓸 STT 가 없으면 처음부터 마이크가 흐리고 까닭과 「앱 열기」가 보인다. 마이크는 누를 수 있다 — 누르면 시작이 늘 하던 대로
     * 판정한다.
     */
    @Test
    fun withoutSttTheMicIsDimmedAndTheReasonShowsFromTheStart() {
        show(stt = false)
        assertEquals(MicLook.UNAVAILABLE, mic().config.getOrNull(MicLookKey))
        assertEquals("받아쓸 수 없음", mic().config.getOrNull(SemanticsProperties.StateDescription))
        assertTrue(mic().config.contains(SemanticsActions.OnClick))
        compose.onNodeWithText("음성 인식 서버를 먼저 설정해 주세요.").assertExists()
        compose.onNodeWithText("앱 열기").performClick()
        assertEquals(1, openedApp)
    }

    /**
     * 「입력하지 못한 받아쓰기」 줄이 있으면 받아쓸 수 없는 까닭(여기서는 연결 없음)보다 그 줄이 먼저다 — 넣지 못한 글은 그 줄에서만
     * 되살릴 수 있다. 까닭은 흐린 마이크로 남는다.
     */
    @Test
    fun thePendingLineWinsOverTheReason() {
        talkloft.processing = CompletableDeferred()
        talkloft.nextResult = FakeResult("나중에 넣을 글")
        runBlocking { useOwnServer(talkloft, "http://100.64.0.10:8080/v1") }
        controller.onFieldStarted(FieldInfo("org.example.chat", 1, InputType.TYPE_CLASS_TEXT, EditorInfo.IME_ACTION_SEND), input)
        controller.micClick()
        controller.micClick()
        controller.onFieldFinished()
        talkloft.processing!!.complete(Unit)
        online = false
        show(stt = false)
        compose.onNodeWithText("입력하지 못한 받아쓰기가 있어요.").assertExists()
        compose.onNodeWithText("인터넷에 연결되지 않았어요. 받아쓰기가 실패할 수 있어요.").assertDoesNotExist()
        assertEquals(MicLook.UNAVAILABLE, mic().config.getOrNull(MicLookKey))
    }

    /** 연결이 없으면 경고와 「설정 열기」(시스템 네트워크 설정)를 처음부터 보인다. */
    @Test
    fun offlineShowsAWarningWithNetworkSettings() {
        online = false
        show()
        assertEquals(MicLook.UNAVAILABLE, mic().config.getOrNull(MicLookKey))
        compose.onNodeWithText("인터넷에 연결되지 않았어요. 받아쓰기가 실패할 수 있어요.").assertExists()
        compose.onNodeWithText("설정 열기").performClick()
        assertEquals(1, openedNetwork)
        assertEquals(0, openedApp)
    }

    /**
     * 마이크 원(76 dp, 원 전체가 단추)은 위 알림 줄·아래 상태 글과 겹치지 않는다. 고리는 원 안에 그리므로 원이 겹치지 않으면 고리도
     * 겹치지 않는다(고리가 원 안에 있는지는 [theRingIsDrawnInsideTheCircleInAContrastingColor] 가 픽셀로 본다). 1.3배 글꼴은
     * 재서 남기기만 한다.
     */
    @Test
    fun theMicClearsTheNoticeAndStatusLines() {
        assertMicRoom()
    }

    @Test
    @Config(qualifiers = "en")
    fun theMicClearsTheNoticeAndStatusLinesInEnglish() {
        assertMicRoom()
    }

    @Test
    fun measureTheMicRoomWithLargeText() {
        assertMicRoom(fontScale = 1.3f)
    }

    @Test
    @Config(qualifiers = "en")
    fun measureTheMicRoomWithLargeTextInEnglish() {
        assertMicRoom(fontScale = 1.3f)
    }

    /** 원·위아래 여백(dp)을 재고, 글꼴 1배면 겹치지 않음을 단언한다. 녹음 중에도 남는 알림 줄을 보려고 연결 없음 경고를 띄운다. */
    private fun assertMicRoom(fontScale: Float = 1f) {
        online = false
        show(fontScale = fontScale)
        val notice = compose.onNodeWithTag("kb_notice_line").fetchSemanticsNode().boundsInRoot
        val circle = compose.onNodeWithTag(MIC_CIRCLE).fetchSemanticsNode().boundsInRoot
        val status = compose.onNodeWithTag("kb_status").fetchSemanticsNode().boundsInRoot
        with(compose.density) {
            val measured = "notice bottom=${notice.bottom.toDp()}, circle=${circle.height.toDp()} " +
                "(${circle.top.toDp()}..${circle.bottom.toDp()}), above=${(circle.top - notice.bottom).toDp()}, " +
                "below=${(status.top - circle.bottom).toDp()}, status=${status.top.toDp()}..${status.bottom.toDp()}"
            println("mic room (font $fontScale): $measured")
            if (fontScale == 1f) {
                assertEquals(measured, MIC_SIZE.toPx(), circle.height, 0.5f)
                assertTrue(measured, notice.bottom <= circle.top + 0.5f)
                assertTrue(measured, circle.bottom <= status.top + 0.5f)
            }
        }
    }

    /**
     * 녹음 중 음량 고리는 원 안쪽 가장자리에 원 바탕(`tertiary`)과 다른 색(`onTertiary`)으로 그려진다. 실제로 그려 픽셀을 본다:
     * 원 위 끝 바로 안(고리 두께의 절반)은 고리 색, 고리 안쪽은 바탕 색, 원 바로 바깥은 패널 바탕과 같다(고리가 밖으로 나가지
     * 않는다). 소리가 없을 때의 가장 얇은 고리([RING_MIN])로 본다.
     */
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun theRingIsDrawnInsideTheCircleInAContrastingColor() {
        // 키보드는 `MaterialTheme` 에 색을 주지 않으므로 기본 밝은 색 묶음이다.
        val ring = lightColorScheme().onTertiary
        val fill = lightColorScheme().tertiary
        show()
        controller.micClick()
        compose.waitForIdle()
        assertEquals(MicLook.RECORDING, mic().config.getOrNull(MicLookKey))
        val circle = compose.onNodeWithTag(MIC_CIRCLE).fetchSemanticsNode().boundsInRoot
        // `captureToImage` 는 Robolectric 에서 그리기 완료를 기다리다 멈춘다 — Compose 뷰를 비트맵에 직접 그린다.
        val root = view!!
        val bitmap = Bitmap.createBitmap(root.width, root.height, Bitmap.Config.ARGB_8888)
        compose.runOnIdle { root.draw(Canvas(bitmap)) }
        with(compose.density) {
            val x = circle.center.x.toInt()
            fun at(y: Float) = Color(bitmap.getPixel(x, y.toInt()))
            val inRing = at(circle.top + RING_MIN.toPx() / 2)
            val inFill = at(circle.top + RING_MAX.toPx() + 4.dp.toPx())
            val justOutside = at(circle.top - 2.dp.toPx())
            val panel = at(circle.top - 6.dp.toPx())
            assertTrue("ring $inRing vs ${ring}", close(inRing, ring))
            assertTrue("fill $inFill vs $fill", close(inFill, fill))
            assertFalse("the ring must differ from the fill", close(ring, fill))
            assertTrue("outside $justOutside vs panel $panel", close(justOutside, panel))
            assertFalse("panel must differ from the ring colour", close(panel, ring))
        }
    }

    private fun close(a: Color, b: Color): Boolean =
        abs(a.red - b.red) < 0.04f && abs(a.green - b.green) < 0.04f && abs(a.blue - b.blue) < 0.04f
}
