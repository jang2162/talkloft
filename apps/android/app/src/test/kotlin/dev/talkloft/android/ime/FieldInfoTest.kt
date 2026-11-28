package dev.talkloft.android.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertEquals
import org.junit.Test

/** D-75 「시험과 확인」 판정 층: 비밀번호 칸(입력 종류 비트 조합 표), 시크릿 칸, 엔터 동작. */
class FieldInfoTest {
    private fun field(inputType: Int = InputType.TYPE_CLASS_TEXT, imeOptions: Int = 0) =
        FieldInfo("org.example.app", 7, inputType, imeOptions)

    @Test
    fun passwordFieldsAreTheFourD75Combinations() {
        val text = InputType.TYPE_CLASS_TEXT
        val number = InputType.TYPE_CLASS_NUMBER
        val table = listOf(
            text or InputType.TYPE_TEXT_VARIATION_PASSWORD to true,
            text or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD to true,
            text or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD to true,
            number or InputType.TYPE_NUMBER_VARIATION_PASSWORD to true,
            // 플래그가 함께 와도 같다.
            text or InputType.TYPE_TEXT_VARIATION_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS to true,
            // 비밀번호가 아닌 것.
            text to false,
            text or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS to false,
            text or InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT to false,
            text or InputType.TYPE_TEXT_VARIATION_URI to false,
            number to false,
            // 숫자 칸의 비밀번호 변형 비트(0x10)는 글자 칸에서 다른 뜻(TYPE_TEXT_VARIATION_URI)이다 — 갈래를 먼저 본다.
            InputType.TYPE_CLASS_PHONE to false,
            InputType.TYPE_CLASS_DATETIME to false,
            InputType.TYPE_NULL to false,
            // 다른 갈래에 글자 변형 비트가 와도 비밀번호가 아니다.
            number or InputType.TYPE_TEXT_VARIATION_PASSWORD to false,
        )
        for ((type, expected) in table) {
            assertEquals("inputType=0x${type.toString(16)}", expected, field(inputType = type).isPassword)
        }
    }

    @Test
    fun incognitoIsTheNoPersonalizedLearningFlag() {
        assertEquals(true, field(imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING).isIncognito)
        assertEquals(
            true,
            field(imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_ACTION_GO).isIncognito,
        )
        assertEquals(false, field(imeOptions = EditorInfo.IME_ACTION_SEARCH).isIncognito)
    }

    @Test
    fun enterUsesTheFieldActionOrANewline() {
        val table = listOf(
            0 to EnterAction.Newline,
            EditorInfo.IME_ACTION_UNSPECIFIED to EnterAction.Newline,
            EditorInfo.IME_ACTION_NONE to EnterAction.Newline,
            EditorInfo.IME_ACTION_SEND to EnterAction.Editor(EditorInfo.IME_ACTION_SEND),
            EditorInfo.IME_ACTION_SEARCH to EnterAction.Editor(EditorInfo.IME_ACTION_SEARCH),
            EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING to
                EnterAction.Editor(EditorInfo.IME_ACTION_DONE),
            // 여러 줄 칸은 동작이 있어도 줄바꿈을 바란다는 표시를 붙인다.
            EditorInfo.IME_ACTION_SEND or EditorInfo.IME_FLAG_NO_ENTER_ACTION to EnterAction.Newline,
        )
        for ((options, expected) in table) {
            assertEquals("imeOptions=0x${options.toString(16)}", expected, field(imeOptions = options).enterAction)
        }
    }

    @Test
    fun theSameFieldIsTheSamePackageAndFieldId() {
        assertEquals(field().key, FieldInfo("org.example.app", 7, 0, 0).key)
        assertEquals(false, field().key == FieldInfo("org.example.app", 8, 0, 0).key)
        assertEquals(false, field().key == FieldInfo("org.example.other", 7, 0, 0).key)
    }
}
