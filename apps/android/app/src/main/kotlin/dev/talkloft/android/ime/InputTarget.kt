package dev.talkloft.android.ime

import android.view.KeyEvent
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection

/** 키보드가 글자를 넣는 칸. 실제는 `InputConnection`, 시험은 가짜다. 클립보드를 쓰지 않는다(D-75 「입력」). */
interface InputTarget {
    /** 커서 앞 `n` 글자. 읽지 못하면 `null`(일부 앱). */
    fun textBeforeCursor(n: Int): String?

    /**
     * 지금 선택된 글(`getSelectedText(0)`). 없거나 읽지 못하면 `null`. 녹음을 시작할 때 한 번 읽어 맥락으로만 넘기고
     * 들고 있지 않는다(D-75 사용자 결정 4).
     */
    fun selectedText(): CharSequence?

    /**
     * 선택이 있으면 커서를 선택 끝으로 옮겨 접는다 — `commitText` 가 선택을 대체하지 않게(D-75 「입력」, 데스크톱 D-62 와
     * 같은 결과). 선택이 없었거나 접었으면 참, 선택이 있는데 끝을 알 수 없어 접지 못했으면 거짓(그때는 넣지 않는다).
     */
    fun collapseSelection(): Boolean

    /** 거짓이면 넣지 못한 것이다(연결이 끊김 등). */
    fun commitText(text: String): Boolean

    fun performEditorAction(action: Int): Boolean

    /** 누르고 떼는 키 하나(`KEYCODE_DEL`·`KEYCODE_ENTER`). */
    fun sendKey(keyCode: Int): Boolean
}

/**
 * `InputConnection` 하나를 감싼 것. 같은 연결을 감싼 것끼리 같다 — 처리가 끝난 때 「그 사이 연결이 바뀌었나」를 이것으로
 * 본다(D-75 「입력」).
 *
 * [selectionEnd] 는 서비스가 `onUpdateSelection`·`EditorInfo.initialSelEnd` 로 아는 선택 끝이다. 선택 끝은 먼저
 * `getExtractedText` 로 읽고, 그것을 주지 않는 앱에서만 이것을 쓴다.
 */
class ConnectionTarget(
    private val connection: InputConnection,
    private val selectionEnd: () -> Int? = { null },
) : InputTarget {
    override fun textBeforeCursor(n: Int): String? = connection.getTextBeforeCursor(n, 0)?.toString()

    override fun selectedText(): CharSequence? = connection.getSelectedText(0)

    override fun collapseSelection(): Boolean {
        if (connection.getSelectedText(0).isNullOrEmpty()) return true
        val extracted = connection.getExtractedText(ExtractedTextRequest(), 0)
        val end = extracted?.takeIf { it.selectionStart >= 0 && it.selectionEnd >= 0 }
            ?.let { it.startOffset + maxOf(it.selectionStart, it.selectionEnd) }
            ?: selectionEnd()
            ?: return false
        return connection.setSelection(end, end)
    }

    override fun commitText(text: String): Boolean = connection.commitText(text, 1)

    override fun performEditorAction(action: Int): Boolean = connection.performEditorAction(action)

    override fun sendKey(keyCode: Int): Boolean =
        connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode)) &&
            connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))

    override fun equals(other: Any?): Boolean = other is ConnectionTarget && other.connection === connection

    override fun hashCode(): Int = System.identityHashCode(connection)
}
