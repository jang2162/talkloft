package dev.talkloft.android.bridge

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.nio.ByteBuffer
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Android Keystore 의 AES-256-GCM 키 하나로 비밀을 감싼다(D-72 「저장소」).
 *
 * - 별칭 `talkloft-secrets`. 사용자 인증을 요구하지 않는다 — 잠금 화면을 바꾸면 인증 키가 무효가 되고, IME 는
 *   잠금 화면 위에서도 뜬다.
 * - StrongBox(API 28+)가 있으면 쓰고, 없으면 TEE 키로 만든다.
 * - 감싼 꼴은 `[IV 길이 1바이트][IV][암호문+태그]` 다. IV 는 Keystore 가 고른다(키가 호출자 IV 를 막는다).
 *
 * Keystore 는 기기 밖으로 키를 내보내지 않으므로, 감싼 파일이 다른 기기로 복사돼도 열리지 않는다.
 * 이 클래스는 JVM 시험에서 돌지 않는다(Robolectric 에 AndroidKeyStore 가 없다) — 기기 확인 몫이다.
 */
class KeystoreSecretCipher(private val alias: String = ALIAS) : SecretCipher {

    override fun seal(plain: ByteArray, aad: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(aad)
        return frame(cipher.iv, cipher.doFinal(plain))
    }

    override fun open(sealed: ByteArray, aad: ByteArray): ByteArray {
        val ivLen = ivLength(sealed)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, existingKey(), GCMParameterSpec(TAG_BITS, sealed, 1, ivLen))
        cipher.updateAAD(aad)
        return cipher.doFinal(sealed, 1 + ivLen, sealed.size - 1 - ivLen)
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    /** 풀 때는 키를 새로 만들지 않는다 — 키가 사라졌으면 새 키로는 어차피 열리지 않고, 「읽지 못함」이 맞다. */
    private fun existingKey(): SecretKey =
        keyStore().getKey(alias, null) as? SecretKey ?: throw IllegalStateException("key_missing")

    @Synchronized
    private fun key(): SecretKey {
        (keyStore().getKey(alias, null) as? SecretKey)?.let { return it }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                return generate(strongBox = true)
            } catch (_: StrongBoxUnavailableException) {
                // StrongBox 가 없는 기기. TEE 키로 내려간다.
            } catch (_: ProviderException) {
                // StrongBox 가 있다고 하면서 키 만들기에 실패하는 기기가 있다. 같은 까닭으로 TEE 로 내려간다.
            }
        }
        return generate(strongBox = false)
    }

    private fun generate(strongBox: Boolean): SecretKey {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setRandomizedEncryptionRequired(true)
            .setUserAuthenticationRequired(false)
            .apply { if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) setIsStrongBoxBacked(true) }
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
            .apply { init(spec) }
            .generateKey()
    }

    companion object {
        const val ALIAS = "talkloft-secrets"
        private const val PROVIDER = "AndroidKeyStore"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val TAG_BITS = 128

        /** `[IV 길이][IV][암호문+태그]`. */
        internal fun frame(iv: ByteArray, body: ByteArray): ByteArray =
            ByteBuffer.allocate(1 + iv.size + body.size).put(iv.size.toByte()).put(iv).put(body).array()

        /**
         * 감싼 꼴의 IV 길이. Keystore GCM 의 IV 는 12바이트지만 12..16 을 받는다. 본문은 적어도 태그(16바이트)다.
         * 꼴이 틀리면 키를 건드리기 전에 `IllegalArgumentException`([FileSecretStore] 가 `decrypt_failed` 로 바꾼다).
         */
        internal fun ivLength(sealed: ByteArray): Int {
            require(sealed.isNotEmpty()) { "empty" }
            val ivLen = sealed[0].toInt() and 0xff
            require(ivLen in 12..16) { "iv_length" }
            require(sealed.size >= 1 + ivLen + TAG_BITS / 8) { "too_short" }
            return ivLen
        }
    }
}
