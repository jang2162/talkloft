package dev.talkloft.android.lint

import com.android.tools.lint.checks.infrastructure.LintDetectorTest
import com.android.tools.lint.checks.infrastructure.TestFile
import com.android.tools.lint.detector.api.Detector
import com.android.tools.lint.detector.api.Issue

class SensitiveLogDetectorTest : LintDetectorTest() {
    override fun getDetector(): Detector = SensitiveLogDetector()
    override fun getIssues(): List<Issue> = listOf(SensitiveLogDetector.ISSUE)

    private val stubs: Array<TestFile> = arrayOf(
        kotlin(
            """
            package dev.talkloft.android.bridge
            interface DictatedText { fun expose(): String; fun charLen(): Int }
            class AppLog { fun info(target: String, message: String) {} }
            """,
        ).indented(),
        kotlin(
            """
            package dev.talkloft.ffi
            interface SensitiveTextInterface { fun expose(): String }
            open class SensitiveText : SensitiveTextInterface { override fun expose(): String = "" }
            """,
        ).indented(),
    )

    fun testExposeInLogsAndTemplatesIsAnError() {
        lint().files(
            *stubs,
            kotlin(
                """
                package dev.talkloft.android
                import android.util.Log
                import dev.talkloft.android.bridge.AppLog
                import dev.talkloft.android.bridge.DictatedText
                import dev.talkloft.ffi.SensitiveText
                fun bad(log: AppLog, t: DictatedText, s: SensitiveText) {
                    log.info("ime", t.expose())
                    Log.d("talkloft", s.expose())
                    val line = "text=${'$'}{t.expose()}"
                    val joined = "text=" + s.expose()
                    println(t.expose())
                }
                """,
            ).indented(),
        ).allowMissingSdk().run().expectErrorCount(5)
    }

    fun testCommittingAndCountingIsClean() {
        lint().files(
            *stubs,
            kotlin(
                """
                package dev.talkloft.android
                import dev.talkloft.android.bridge.AppLog
                import dev.talkloft.android.bridge.DictatedText
                interface Target { fun commitText(text: String): Boolean }
                class Other { fun expose(): String = "" }
                fun good(log: AppLog, t: DictatedText, target: Target, o: Other) {
                    val body = t.expose()
                    target.commitText(body)
                    target.commitText(t.expose())
                    log.info("ime", "chars=${'$'}{t.charLen()}")
                    log.info("ime", "other=${'$'}{o.expose()}")
                }
                """,
            ).indented(),
        ).allowMissingSdk().run().expectClean()
    }
}
