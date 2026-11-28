package dev.talkloft.android.bridge

/**
 * 기록 화면의 한 줄(ffi `HistoryItemView` 를 파사드 타입으로 감싼 것). 글은 [DictatedText] 라 `toString` 에 내용이 없다 —
 * ffi 레코드는 `SensitiveText` 를 들어 가짜 파사드가 만들 수 없으므로 세션 결과와 같이 감싼다(android.md 「자리」).
 */
class HistoryEntry(
    val id: String,
    val createdAtMs: Long,
    /** 입력 대상 앱(Android 패키지 이름). */
    val appId: String?,
    val profileId: String?,
    /** storage.md `utterance.status`. */
    val status: String,
    /** 보일 결과: 가장 최근 수정 → 최종 글 → 치환 후 글. */
    val text: DictatedText?,
    val corrected: Boolean,
) {
    override fun toString(): String = "HistoryEntry(id=$id, status=$status, chars=${text?.charLen()})"
}

/** 한 발화 보기. */
class HistoryDetail(
    val entry: HistoryEntry,
    val rawText: DictatedText?,
    val replacedText: DictatedText?,
    val finalText: DictatedText?,
    val correctedText: DictatedText?,
    val sttProvider: String?,
    val sttModel: String?,
    val llmProvider: String?,
    val llmModel: String?,
    val audioMs: Long?,
    val latencyMs: Long?,
) {
    override fun toString(): String = "HistoryDetail(${entry.id})"
}

/** 진단 정보의 설정 사본 한 파일(가림을 거친 YAML). 프롬프트 사용자 층이 들 수 있어 [DictatedText] 로 든다. */
class DiagnosticsFile(val name: String, val text: DictatedText) {
    override fun toString(): String = "DiagnosticsFile($name, chars=${text.charLen()})"
}
