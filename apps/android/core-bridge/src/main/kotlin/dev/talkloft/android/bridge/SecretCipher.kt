package dev.talkloft.android.bridge

/**
 * 비밀 값을 감싸고 푸는 것. 실제 구현은 [KeystoreSecretCipher] 이고, 파일 저장 규칙([FileSecretStore])은
 * Keystore 없이 JVM 시험에서 가짜 구현으로 본다.
 *
 * [aad] 는 암호화하지 않지만 함께 인증하는 값이다. [FileSecretStore] 는 비밀 이름을 넣어, 한 이름의 파일을 다른
 * 이름 자리로 옮겨 놓으면 풀리지 않게 한다.
 */
interface SecretCipher {
    fun seal(plain: ByteArray, aad: ByteArray): ByteArray
    fun open(sealed: ByteArray, aad: ByteArray): ByteArray
}
