package dev.talkloft.android.bridge

import dev.talkloft.ffi.SecretStore
import dev.talkloft.ffi.SecretStoreException
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * ffi 의 [SecretStore] 구현: 비밀 하나를 [dir] 아래 파일 하나로, [cipher] 로 감싸 둔다(D-72 「저장소」).
 *
 * 약속(ffi.md 「겉면」): 없으면 `null`, 지웠으면 `true`·원래 없었으면 `false`, 실패는
 * [SecretStoreException.Failed] 이고 `reason` 에 값을 넣지 않는다. 그 밖의 예외를 밖으로 던지지 않는다 —
 * Rust 쪽에서 「읽지 못함」으로 바뀌어야 할 일이 패닉이 되지 않게 하려는 것이다.
 *
 * - 파일 이름은 비밀 이름의 UTF-8 을 16진수로 쓴 것이다(`<hex>.secret`). 이름에 `/`·`..` 가 있어도 폴더를
 *   벗어나지 않고, 대소문자를 가리지 않는 파일 시스템에서도 겹치지 않는다.
 * - 파일 꼴은 `[판 1바이트][cipher.seal 결과]` 이고, 비밀 이름을 AAD 로 함께 인증한다.
 * - 쓰기는 같은 폴더의 임시 파일에 쓴 뒤 이름을 바꾼다. 반쯤 쓴 파일이 남지 않는다.
 */
class FileSecretStore(private val dir: File, private val cipher: SecretCipher) : SecretStore {

    override fun get(name: String): String? = guard("read") {
        val file = fileFor(name)
        if (!file.exists()) return@guard null
        val bytes = file.readBytes()
        if (bytes.isEmpty() || bytes[0] != FORMAT) fail("unknown_format")
        val plain = try {
            cipher.open(bytes.copyOfRange(1, bytes.size), aad(name))
        } catch (e: Exception) {
            fail("decrypt_failed", e)
        }
        try {
            String(plain, Charsets.UTF_8)
        } finally {
            plain.fill(0)
        }
    }

    override fun set(name: String, value: String): Unit = guard("write") {
        if (!dir.isDirectory && !dir.mkdirs()) fail("mkdir_failed")
        val plain = value.toByteArray(Charsets.UTF_8)
        val sealed = try {
            cipher.seal(plain, aad(name))
        } catch (e: Exception) {
            fail("encrypt_failed", e)
        } finally {
            plain.fill(0)
        }
        val tmp = File.createTempFile("tmp", ".part", dir)
        try {
            tmp.writeBytes(byteArrayOf(FORMAT) + sealed)
            Files.move(tmp.toPath(), fileFor(name).toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
        } finally {
            tmp.delete()
        }
    }

    override fun delete(name: String): Boolean = guard("delete") {
        val file = fileFor(name)
        if (!file.exists()) return@guard false
        if (!file.delete()) fail("delete_failed")
        true
    }

    internal fun fileFor(name: String): File = File(dir, fileName(name))

    private fun aad(name: String): ByteArray = (AAD_PREFIX + name).toByteArray(Charsets.UTF_8)

    /** 실패 사유는 단계와 예외 클래스 이름뿐이다. 예외 메시지는 값이나 경로를 담을 수 있어 넣지 않는다. */
    private inline fun <T> guard(step: String, block: () -> T): T = try {
        block()
    } catch (e: SecretStoreException) {
        throw e
    } catch (e: Exception) {
        throw SecretStoreException.Failed("${step}_failed: ${e.javaClass.simpleName}")
    }

    private fun fail(reason: String, cause: Exception? = null): Nothing =
        throw SecretStoreException.Failed(if (cause == null) reason else "$reason: ${cause.javaClass.simpleName}")

    companion object {
        private const val FORMAT: Byte = 1
        private const val AAD_PREFIX = "talkloft-secret:v1:"

        internal fun fileName(name: String): String =
            name.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) } + ".secret"
    }
}

