package dev.talkloft.android.lint

import com.android.tools.lint.checks.infrastructure.LintDetectorTest
import com.android.tools.lint.checks.infrastructure.TestFile
import com.android.tools.lint.detector.api.Detector
import com.android.tools.lint.detector.api.Issue

/** 리뷰가 쓴 위반 꼴 11개 가운데 잡는 10개를 하나씩, 못 보는 꼴(문서에 적은 것)과 막지 않을 꼴을 고정한다. */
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

    private fun run(body: String) = lint().files(
        *stubs,
        kotlin(
            """
            package dev.talkloft.android
            import android.util.Log
            import dev.talkloft.android.bridge.AppLog
            import dev.talkloft.android.bridge.DictatedText
            import dev.talkloft.ffi.SensitiveText
            interface Target { fun commitText(text: String): Boolean }
            class Other { fun expose(): String = "" }
            fun use(log: AppLog, t: DictatedText, s: SensitiveText, target: Target, o: Other, out: (String) -> Unit): Any? {
                $body
                return null
            }
            """,
        ).indented(),
    ).allowMissingSdk().run()

    private fun flags(body: String) {
        run(body).expectErrorCount(1)
    }

    private fun clean(body: String) {
        run(body).expectClean()
    }

    // --- 잡는 꼴 (리뷰의 11 꼴 가운데 10) ---
    fun testAppLogArgument() {
        flags("""log.info("ime", t.expose())""")
    }
    fun testAndroidLogArgument() {
        flags("""Log.i("t", s.expose())""")
    }
    fun testPrintln() {
        flags("""println(t.expose())""")
    }
    fun testConcatenationInsideALogCall() {
        flags("""Log.i("t", "x=" + t.expose())""")
    }
    fun testExceptionConstructor() {
        flags("""throw IllegalStateException(t.expose())""")
    }
    fun testErrorFunction() {
        flags("""error(t.expose())""")
    }
    fun testLazyRequireMessage() {
        flags("""require(target.commitText("")) { t.expose() }""")
    }
    fun testSingleInjectionTemplate() {
        flags("""val line = "${'$'}{t.expose()}"""")
    }
    fun testStringBuilderAppend() {
        flags("""val b = StringBuilder().append(t.expose())""")
    }
    fun testStringFormat() {
        flags("""val f = String.format("%s", t.expose())""")
    }
    fun testKotlinFormat() {
        flags("""val f = "%s".format(t.expose())""")
    }
    fun testStringPlus() {
        flags("""val p = "a".plus(t.expose())""")
    }

    // --- 보지 않는 꼴 (KDoc 「보지 않는 것」, android.md 「HostInfo·로그」) ---
    fun testDocumentedBlindSpotsAreNotFlagged() {
        clean(
        """
        val joined = listOf(t.expose()).joinToString()
        val body = t.expose()
        log.info("ime", body)
        out(body)
        """,
        )
    }

    /** 람다는 그것을 받는 호출이 내보내는 곳이 아니면 거기서 멈춘다 — 람다 안에서 넣는 것이 바깥 로그로 세지지 않는다. */
    fun testALambdaStopsTheWalkUnlessItsCallIsASink() {
        clean("""log.info("ime", "n=" + listOf(1).count { target.commitText(t.expose()) })""")
    }

    // --- 막지 않을 꼴 ---
    fun testCommittingCountingAndOtherClassesAreClean() {
        clean(
        """
        val body = t.expose()
        target.commitText(body)
        target.commitText(t.expose())
        log.info("ime", "chars=${'$'}{t.charLen()}")
        log.info("ime", "other=${'$'}{o.expose()}")
        listOf(1).forEach { target.commitText(t.expose()) }
        """,
        )
    }
}
