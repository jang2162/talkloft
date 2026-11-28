package dev.talkloft.android.bridge

import dev.talkloft.ffi.DictationStatus
import dev.talkloft.ffi.InsertMode
import dev.talkloft.ffi.SessionState

/**
 * FFI 너머의 내용 하나(받아쓴 글, 선택 텍스트). 실제 파사드는 생성 바인딩의 `SensitiveText` 를 감싸고, 가짜 파사드는 글자를
 * 그대로 든다 — `SensitiveText` 는 만들 때 Rust 를 부르므로 `.so` 없는 시험에서 쓸 수 없다(android.md 「자리」).
 *
 * [expose] 는 입력하는 자리(`commitText`)와 화면에 보이는 자리에서만 부른다. 로그·예외 메시지에는 [charLen] 만 싣는다
 * (D-72, lint 규칙 `TalkloftSensitiveLog`). `toString` 은 내용을 싣지 않는다.
 */
interface DictatedText {
    fun expose(): String

    /** 글자 수(유니코드 스칼라 값 수). */
    fun charLen(): Int
}

/** 받아쓰기를 시작할 때 주는 것(ffi `DictationStart`). `toString` 에 선택 텍스트를 싣지 않는다. */
class DictationRequest(
    /** 입력 대상 앱의 패키지 이름(`EditorInfo.packageName`). */
    val appPackage: String?,
    /** 키보드의 프로필 칩으로 고른 프로필. */
    val profileId: String? = null,
    /** 녹음을 시작할 때 읽은 선택 텍스트(맥락 방식, D-75 작업 C). */
    val selection: CharSequence? = null,
    /** 거짓이면 기록하지 않는다(시크릿 칸, D-75 「개인정보」). */
    val recordHistory: Boolean = true,
) {
    override fun toString(): String =
        "DictationRequest(appPackage=$appPackage, profileId=$profileId, selectionChars=${selection?.length}, recordHistory=$recordHistory)"
}

/** 세션 진행(ffi `SessionListener`). 내용은 없다. 콜백은 Rust 나 녹음 스레드에서 오므로 메인 스레드로 옮겨 그린다. */
interface DictationListener {
    fun onState(state: SessionState)
    fun onChunkTranscribed(transcribed: Int)
    fun onLevel(level: Float)
}

/**
 * 받아쓰기 한 번(ffi `DictationSession`). [feed] 는 녹음 스레드에서, [finish] 는 코루틴에서 부른다. [cancel] 은 언제든
 * 된다. 다 쓰면 [close] 한다.
 */
interface Dictation : AutoCloseable {
    val utteranceId: String

    /** PCM16 리틀 엔디언 모노. `sampleRate` 는 첫 호출의 값으로 고정된다. */
    fun feed(pcm16le: ByteArray, sampleRate: Int)

    suspend fun finish(): DictationResult

    fun cancel()
}

/** `finish` 의 결과(ffi `DictationOutcome` 가운데 키보드가 쓰는 것). `toString` 에 글을 싣지 않는다. */
class DictationResult(
    val utteranceId: String,
    val status: DictationStatus,
    /** 넣을 글. [status] 가 `INSERT` 일 때만 있다. */
    val text: DictatedText?,
    val profileId: String?,
    /** 프로필의 `output.mode`(미리보기 띠는 D-75 작업 C). */
    val insertMode: InsertMode,
    /** 넣은 뒤 엔터를 한 번 보낸다(`output.press_enter`). */
    val pressEnter: Boolean,
    /** STT 실패의 까닭 코드. */
    val sttFailure: String?,
    val recorded: Boolean,
) {
    override fun toString(): String =
        "DictationResult(utteranceId=$utteranceId, status=$status, textChars=${text?.charLen()}, profileId=$profileId, " +
            "insertMode=$insertMode, pressEnter=$pressEnter, sttFailure=$sttFailure, recorded=$recorded)"
}
