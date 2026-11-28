package dev.talkloft.android.bridge

/**
 * 「새 기기 연결」의 연결 코드(ffi `SyncLinkCodeView`). 동기화 키가 들어 있어 글은 [DictatedText] 로 든다 — 실제 파사드는
 * 생성 바인딩의 `SensitiveText` 를 감싸고, `toString` 에 글이 없다. 꺼내는 자리는 QR 그리기와 「복사」뿐이고, 화면 저장
 * 상태(`rememberSaveable`)·로그에 넣지 않는다(lint `TalkloftSensitiveLog` 가 `expose()` 의 로그·문자열을 막는다).
 */
class SyncLinkCode(val code: DictatedText, val expiresAtMs: Long) {
    override fun toString(): String = "SyncLinkCode(chars=${code.charLen()}, expiresAtMs=$expiresAtMs)"
}

/** 연결 코드의 앞부분(host `LINK_CODE_SCHEME`). 붙여 넣은 것이 초대 링크인지 연결 코드인지 가린다. */
const val SYNC_LINK_CODE_PREFIX = "talkloft-sync:"

/** 복구 암호문구의 가장 짧은 길이(글자 수, NFC 뒤 유니코드 스칼라). `talkloft-sync` 의 `MIN_PASSPHRASE_CHARS` 와 같다. */
const val SYNC_MIN_PASSPHRASE_CHARS = 12

/** 복구 암호문구의 길이(NFC 뒤 코드 포인트 수). 값 자체는 남기지 않는다. */
fun syncPassphraseLength(text: CharSequence): Int {
    val nfc = java.text.Normalizer.normalize(text, java.text.Normalizer.Form.NFC)
    return nfc.codePointCount(0, nfc.length)
}
