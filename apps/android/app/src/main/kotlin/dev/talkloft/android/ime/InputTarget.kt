package dev.talkloft.android.ime

import android.view.KeyEvent
import android.view.inputmethod.InputConnection

/** 키보드가 글자를 넣는 칸. 실제는 `InputConnection`, 시험은 가짜다. 클립보드를 쓰지 않는다(D-75 「입력」). */
interface InputTarget {
    /** 커서 앞 `n` 글자. 읽지 못하면 `null`(일부 앱). */
    fun textBeforeCursor(n: Int): String?

    /** 거짓이면 넣지 못한 것이다(연결이 끊김 등). */
    fun commitText(text: String): Boolean

    fun performEditorAction(action: Int): Boolean

    /** 누르고 떼는 키 하나(`KEYCODE_DEL`·`KEYCODE_ENTER`). */
    fun sendKey(keyCode: Int): Boolean
}

/**
 * `InputConnection` 하나를 감싼 것. 같은 연결을 감싼 것끼리 같다 — 처리가 끝난 때 「그 사이 연결이 바뀌었나」를 이것으로
 * 본다(D-75 「입력」).
 */
class ConnectionTarget(private val connection: InputConnection) : InputTarget {
    override fun textBeforeCursor(n: Int): String? = connection.getTextBeforeCursor(n, 0)?.toString()

    override fun commitText(text: String): Boolean = connection.commitText(text, 1)

    override fun performEditorAction(action: Int): Boolean = connection.performEditorAction(action)

    override fun sendKey(keyCode: Int): Boolean =
        connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode)) &&
            connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))

    override fun equals(other: Any?): Boolean = other is ConnectionTarget && other.connection === connection

    override fun hashCode(): Int = System.identityHashCode(connection)
}
