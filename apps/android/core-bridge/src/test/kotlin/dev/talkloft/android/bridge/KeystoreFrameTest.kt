package dev.talkloft.android.bridge

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Test

/** Keystore 를 건드리지 않는 감싼 꼴 `[IV 길이][IV][암호문+태그]` 의 읽기·쓰기. */
class KeystoreFrameTest {
    private fun rejects(bytes: ByteArray, reason: String) {
        try {
            KeystoreSecretCipher.ivLength(bytes)
            fail("expected rejection: $reason")
        } catch (e: IllegalArgumentException) {
            assertEquals(reason, e.message)
        }
    }

    @Test
    fun framesAndReadsBackTheIvLength() {
        val iv = ByteArray(12) { it.toByte() }
        val body = ByteArray(16 + 5) { 7 }
        val framed = KeystoreSecretCipher.frame(iv, body)
        assertEquals(1 + 12 + 21, framed.size)
        assertEquals(12, KeystoreSecretCipher.ivLength(framed))
        assertArrayEquals(iv, framed.copyOfRange(1, 13))
        assertArrayEquals(body, framed.copyOfRange(13, framed.size))
    }

    @Test
    fun acceptsIvLengthsTwelveToSixteenWithAtLeastATag() {
        for (len in 12..16) {
            assertEquals(len, KeystoreSecretCipher.ivLength(KeystoreSecretCipher.frame(ByteArray(len), ByteArray(16))))
        }
    }

    @Test
    fun rejectsMalformedFrames() {
        rejects(ByteArray(0), "empty")
        rejects(KeystoreSecretCipher.frame(ByteArray(11), ByteArray(16)), "iv_length")
        rejects(KeystoreSecretCipher.frame(ByteArray(17), ByteArray(16)), "iv_length")
        // 길이 바이트는 부호 없이 읽는다: 0xff 는 255 라 거절된다(음수로 읽어 범위를 빠져나가지 않는다).
        rejects(byteArrayOf(0xff.toByte()) + ByteArray(300), "iv_length")
        rejects(KeystoreSecretCipher.frame(ByteArray(12), ByteArray(15)), "too_short")
        rejects(byteArrayOf(12) + ByteArray(12), "too_short")
    }
}
