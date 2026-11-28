package dev.talkloft.android.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo

/**
 * 입력 칸이 스스로 알린 것(`EditorInfo`) 가운데 키보드가 쓰는 것. 판정은 Android 비트를 읽는 것이라 Kotlin 에 둔다
 * (D-75 「앱 구성」: 플랫폼을 모르는 판정만 Rust).
 */
data class FieldInfo(
    /** 입력 대상 앱(`EditorInfo.packageName`). 없을 수 있다. */
    val packageName: String?,
    val fieldId: Int,
    val inputType: Int,
    val imeOptions: Int,
) {
    /** 「입력하지 못한 받아쓰기 · 넣기」의 같은 칸 판정(D-75 「녹음 흐름」): 같은 앱 + 같은 `fieldId`. */
    val key: FieldKey get() = FieldKey(packageName, fieldId)

    /** 비밀번호 칸이면 마이크를 끈다(D-75 「개인정보」). 선택 텍스트도 읽지 않는다. */
    val isPassword: Boolean get() = isPassword(inputType)

    /** 시크릿 칸(`IME_FLAG_NO_PERSONALIZED_LEARNING`)이면 받아쓰되 기록하지 않는다. */
    val isIncognito: Boolean get() = imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0

    /** 엔터 단추가 할 일: 칸의 `imeOptions` 동작이 있으면 그 동작, 없으면 줄바꿈(D-75 「키보드 모양」). */
    val enterAction: EnterAction get() = enterAction(imeOptions)

    companion object {
        fun of(info: EditorInfo): FieldInfo = FieldInfo(info.packageName, info.fieldId, info.inputType, info.imeOptions)

        fun isPassword(inputType: Int): Boolean {
            val variation = inputType and InputType.TYPE_MASK_VARIATION
            return when (inputType and InputType.TYPE_MASK_CLASS) {
                InputType.TYPE_CLASS_TEXT -> variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
                InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
                else -> false
            }
        }

        fun enterAction(imeOptions: Int): EnterAction {
            if (imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0) return EnterAction.Newline
            return when (val action = imeOptions and EditorInfo.IME_MASK_ACTION) {
                EditorInfo.IME_ACTION_NONE, EditorInfo.IME_ACTION_UNSPECIFIED -> EnterAction.Newline
                else -> EnterAction.Editor(action)
            }
        }
    }
}

data class FieldKey(val packageName: String?, val fieldId: Int)

sealed interface EnterAction {
    /** 줄바꿈 키(`KEYCODE_ENTER`)를 보낸다. */
    data object Newline : EnterAction

    /** `performEditorAction(id)`(보내기·검색·다음 등). */
    data class Editor(val id: Int) : EnterAction
}
