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
    /**
     * 있으면 바로 넣지 않고 미리보기 띠를 연다(D-75 사용자 결정 3). 열지는 Rust 가 정했다(`output.mode`). 띠를
     * 닫으면 [Talkloft.reportInsert] 대신 [Talkloft.reportPreview] 로 알리고 [PreviewDraft.close] 한다.
     */
    val preview: PreviewDraft? = null,
    /**
     * 통합 처리(D-74)로 시작한 발화의 결과: `ok`, `fallback_<분류>`(릴레이에 닿지 않거나 실패해 단계별로 다시 함),
     * `cancelled`. 단계별 발화는 `null`. `FAILED` 이고 `fallback_*` 면 「릴레이에 닿지 않았다」를 보인다.
     */
    val relayOutcome: String? = null,
    /** 릴레이 계정의 이번 달 한도에 닿았고 지금 알릴 것이면 그 한도(D-99). 되풀이하지 않을지는 Rust 가 정했다. */
    val relayLimit: RelayLimit? = null,
) {
    override fun toString(): String =
        "DictationResult(utteranceId=$utteranceId, status=$status, textChars=${text?.charLen()}, profileId=$profileId, " +
            "insertMode=$insertMode, pressEnter=$pressEnter, sttFailure=$sttFailure, recorded=$recorded, " +
            "preview=${preview != null}, relayOutcome=$relayOutcome, relayLimit=$relayLimit)"
}

/** 넘은 릴레이 한도. [tokens] 면 정리 토큰, 아니면 음성 시간이다. [resetsAtMs] 는 다시 쓸 수 있는 때. */
data class RelayLimit(val tokens: Boolean, val resetsAtMs: Long?)

/**
 * 미리보기 띠에서 다루는 결과 하나(ffi `PreviewDraft`). 조각을 누르면 정리본과 원문(사전 치환까지)을 오간다 — 데스크톱
 * 「원문 되돌리기」의 모바일 꼴이다. 글자 고치기·지우기는 없다(D-75 「입력」). 메인 스레드에서 불러도 된다(메모리 안의 일).
 */
interface PreviewDraft : AutoCloseable {
    fun segments(): List<PreviewSegment>

    /** 조각 `index` 를 정리본 ↔ 원문으로. 바뀌었으면 참(없는 조각, 되돌릴 수 없는 조각은 거짓). */
    fun toggle(index: Int): Boolean

    /** 넣을 글: 조각을 처음 사이 공백으로 잇는다. */
    fun text(): DictatedText

    /** 되돌린 조각 수. */
    fun editCount(): Int
}

/** 띠의 조각 하나(ffi `PreviewSegment`). `toString` 에 글을 싣지 않는다. */
class PreviewSegment(
    /** 지금 보이는 글. */
    val text: DictatedText,
    /** 이 조각의 원문(LLM 입력의 그 부분). 빌 수 있다. */
    val original: DictatedText,
    val reverted: Boolean,
    /** 원문이 있고 정리본과 다르다. 아니면 눌러도 바뀌지 않는다. */
    val revertible: Boolean,
    /** 정리가 크게 바꾼 조각(말투·종결 어미·단어 차이). */
    val marked: Boolean,
) {
    override fun toString(): String =
        "PreviewSegment(chars=${text.charLen()}, reverted=$reverted, revertible=$revertible, marked=$marked)"
}
