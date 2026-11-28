package dev.talkloft.android.ime

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.bridge.FakeDictatedText
import dev.talkloft.android.bridge.PreviewSegment
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/**
 * 띠 조각의 접근성(D-75 사용자 결정 3, 리뷰 반영): 되돌릴 수 있는 조각은 클릭 동작과 그 이름을 갖고(TalkBack 두 번 탭이 그
 * 동작이다), 조각 글이 그대로 읽힌다. 되돌릴 수 없는 조각은 클릭 동작이 없다.
 */
@RunWith(AndroidJUnit4::class)
@Config(qualifiers = "ko")
class PreviewSegmentRowTest {
    @get:Rule
    val compose = createComposeRule()

    private fun segment(text: String, revertible: Boolean) =
        PreviewSegment(FakeDictatedText(text), FakeDictatedText("원문"), reverted = false, revertible = revertible, marked = false)

    @Test
    fun aRevertibleSegmentHasANamedClickActionAndKeepsItsText() {
        var toggled = 0
        compose.setContent { PreviewSegmentRow(segment("내일 회의는 10시로 옮기자.", revertible = true)) { toggled++ } }
        // 조각 글로 찾힌다 — contentDescription 이 글 읽기를 가리지 않는다.
        val node = compose.onNodeWithText("내일 회의는 10시로 옮기자.", useUnmergedTree = false)
        node.assertHasClickAction()
        node.assert(
            SemanticsMatcher("click label") {
                it.config.getOrNull(SemanticsActions.OnClick)?.label == "정리한 문장과 말한 그대로를 오가기"
            },
        )
        // 접근성 서비스가 보내는 동작(두 번 탭)으로 오간다.
        node.performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(1, toggled)
    }

    @Test
    fun aSegmentThatCannotRevertHasNoClickAction() {
        var toggled = 0
        compose.setContent { PreviewSegmentRow(segment("같은 문장.", revertible = false)) { toggled++ } }
        compose.onNodeWithText("같은 문장.").assertHasNoClickAction()
        assertEquals(0, toggled)
    }
}
