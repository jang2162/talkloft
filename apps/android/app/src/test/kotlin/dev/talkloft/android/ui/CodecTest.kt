package dev.talkloft.android.ui

import dev.talkloft.android.bridge.DiagnosticsFile
import dev.talkloft.android.bridge.FakeDictatedText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.security.MessageDigest

/** QR 읽기·그리기, 진단 정보 덩이, 앱 안 라이선스 고지(JVM). */
class CodecTest {
    @get:Rule
    val tmp = TemporaryFolder()

    @Test
    fun aDrawnQrReadsBackAndNoiseReadsNothing() {
        val link = "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net"
        val m = QrEncoder.encode(link, 400)
        assertEquals(link, QrDecoder().decode(QrEncoder.luma(m), m.width, m.height))
        // 행 간격(rowStride)이 폭보다 긴 카메라 평면.
        val stride = m.width + 16
        val padded = ByteArray(stride * m.height) { i -> if (i % stride < m.width) QrEncoder.luma(m)[(i / stride) * m.width + i % stride] else 0 }
        assertEquals(link, QrDecoder().decode(padded, m.width, m.height, stride))
        val noise = ByteArray(200 * 200) { (it * 31 % 251).toByte() }
        assertNull(QrDecoder().decode(noise, 200, 200))
    }

    @Test
    fun theDiagnosticsReportCarriesFactsFilesSettingsAndLogLines() {
        val dir = tmp.newFolder("data")
        File(dir, "settings.db").writeBytes(ByteArray(12))
        val report = diagnosticsReport(
            DiagnosticsFacts("0.4.0", 4000, "debug", 34, "Google Pixel 8", "ready"),
            dir,
            listOf(DiagnosticsFile("config.yaml", FakeDictatedText("version: 1\nstt:\n  remote: home\n"))),
            listOf("INFO talkloft_android::app core open: opened"),
        )
        for (part in listOf("app_version: 0.4.0 (4000, debug)", "android_sdk: 34", "settings.db: 12 bytes", "## settings/config.yaml", "remote: home", "core open: opened")) {
            assertTrue(part, part in report)
        }
        assertTrue("(unreadable)" in diagnosticsReport(DiagnosticsFacts("0", 0, "debug", 26, "x", "opening"), dir, null, emptyList()))
    }

    /**
     * ONNX Runtime 고지 원문(android.md 「릴리스 확인」: 이것이 앱에 있어야 APK 를 배포할 수 있다)이 THIRD_PARTY_NOTICES.md 가 적은
     * sha256(64자) 과 같은지.
     */
    @Test
    fun theBundledOnnxRuntimeNoticesMatchTheRecordedHashes() {
        val repo = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "THIRD_PARTY_NOTICES.md").isFile }
        val notices = File(repo, "THIRD_PARTY_NOTICES.md").readText()
        val assets = File(repo, "apps/android/app/src/main/assets/notices")
        for ((file, label) in listOf("onnxruntime-LICENSE.txt" to "`LICENSE` sha256", "onnxruntime-ThirdPartyNotices.txt" to "`ThirdPartyNotices.txt` sha256")) {
            val hex = MessageDigest.getInstance("SHA-256").digest(File(assets, file).readBytes()).joinToString("") { "%02x".format(it) }
            val recorded = Regex(Regex.escape(label) + " `([0-9a-f]{64})`").find(notices)?.groupValues?.get(1)
                ?: error("THIRD_PARTY_NOTICES.md has no $label line")
            assertEquals(file, recorded, hex)
        }
        assertTrue("MIT License" in File(assets, "onnxruntime-LICENSE.txt").readText())
        assertFalse(File(assets, "THIRD_PARTY_NOTICES.md").exists()) // 그 파일은 빌드가 저장소 루트에서 복사한다(한 원본).
    }
}
