package dev.talkloft.android.bridge

import dev.talkloft.ffi.SecretStoreException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Keystore 대신 소프트웨어 AES-GCM 키로 같은 꼴을 만든다. 파일 저장 규칙만 본다. */
private class SoftwareGcmCipher(private val key: SecretKey = newKey()) : SecretCipher {
    var failSeal = false

    override fun seal(plain: ByteArray, aad: ByteArray): ByteArray {
        if (failSeal) throw IllegalStateException("boom")
        val iv = ByteArray(12).also { SecureRandom().nextBytes(it) }
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(128, iv))
        c.updateAAD(aad)
        return byteArrayOf(iv.size.toByte()) + iv + c.doFinal(plain)
    }

    override fun open(sealed: ByteArray, aad: ByteArray): ByteArray {
        val ivLen = sealed[0].toInt()
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed, 1, ivLen))
        c.updateAAD(aad)
        return c.doFinal(sealed, 1 + ivLen, sealed.size - 1 - ivLen)
    }

    companion object {
        fun newKey(): SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    }
}

class FileSecretStoreTest {
    @get:Rule val tmp = TemporaryFolder()

    private val value = "sk-테스트-값-🔑-0123456789"

    private fun store(dir: File = File(tmp.root, "secrets"), cipher: SecretCipher = SoftwareGcmCipher()) =
        FileSecretStore(dir, cipher)

    private fun expectFailed(block: () -> Unit): SecretStoreException.Failed {
        try {
            block()
        } catch (e: SecretStoreException.Failed) {
            return e
        }
        fail("expected SecretStoreException.Failed")
        throw AssertionError()
    }

    @Test
    fun missingSecretReadsNullAndDeleteReportsFalse() {
        val s = store()
        assertNull(s.get("anthropic"))
        assertFalse(s.delete("anthropic"))
    }

    @Test
    fun roundTripsUnicodeEmptyAndOverwrite() {
        val s = store()
        s.set("anthropic", value)
        assertEquals(value, s.get("anthropic"))
        s.set("anthropic", "second")
        assertEquals("second", s.get("anthropic"))
        s.set("empty", "")
        assertEquals("", s.get("empty"))
    }

    @Test
    fun deleteRemovesTheSecret() {
        val s = store()
        s.set("deepgram", value)
        assertTrue(s.delete("deepgram"))
        assertNull(s.get("deepgram"))
        assertFalse(s.delete("deepgram"))
    }

    @Test
    fun fileHoldsNoPlaintextAndNameStaysInsideTheFolder() {
        val dir = File(tmp.root, "secrets")
        val s = store(dir)
        s.set("../escape/키", value)
        val files = dir.listFiles()!!.toList()
        assertEquals(1, files.size)
        assertEquals(dir.canonicalFile, files[0].canonicalFile.parentFile)
        assertTrue(files[0].name.matches(Regex("[0-9a-f]+\\.secret")))
        val raw = files[0].readBytes().toString(Charsets.ISO_8859_1)
        assertFalse(raw.contains("sk-"))
        assertFalse(String(files[0].readBytes(), Charsets.UTF_8).contains(value))
        assertEquals(value, s.get("../escape/키"))
    }

    @Test
    fun secretMovedToAnotherNameDoesNotOpen() {
        val dir = File(tmp.root, "secrets")
        val s = store(dir)
        s.set("anthropic", value)
        s.fileFor("anthropic").renameTo(s.fileFor("deepgram"))
        val e = expectFailed { s.get("deepgram") }
        assertTrue(e.reason, e.reason.startsWith("decrypt_failed"))
        assertFalse(e.reason.contains(value))
    }

    @Test
    fun corruptOrUnknownFilesFailWithoutTheValue() {
        val s = store()
        s.set("anthropic", value)
        val file = s.fileFor("anthropic")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 1).toByte()
        file.writeBytes(bytes)
        val corrupt = expectFailed { s.get("anthropic") }
        assertTrue(corrupt.reason, corrupt.reason.startsWith("decrypt_failed"))

        file.writeBytes(byteArrayOf(9, 1, 2, 3))
        assertEquals("unknown_format", expectFailed { s.get("anthropic") }.reason)

        file.writeBytes(ByteArray(0))
        assertEquals("unknown_format", expectFailed { s.get("anthropic") }.reason)
    }

    @Test
    fun sealFailureLeavesNoFileAndCarriesNoValue() {
        val dir = File(tmp.root, "secrets")
        val cipher = SoftwareGcmCipher().apply { failSeal = true }
        val s = store(dir, cipher)
        val e = expectFailed { s.set("anthropic", value) }
        assertEquals("encrypt_failed: IllegalStateException", e.reason)
        assertTrue(dir.listFiles().isNullOrEmpty())
    }

    @Test
    fun unexpectedIoErrorBecomesFailed() {
        // 폴더 자리에 파일이 있으면 만들 수 없다.
        val blocker = File(tmp.root, "secrets").apply { writeText("x") }
        val e = expectFailed { store(blocker).set("anthropic", value) }
        assertEquals("mkdir_failed", e.reason)
    }
}
