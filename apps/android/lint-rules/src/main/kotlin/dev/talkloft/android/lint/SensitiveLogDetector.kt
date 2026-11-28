package dev.talkloft.android.lint

import com.android.tools.lint.client.api.IssueRegistry
import com.android.tools.lint.client.api.Vendor
import com.android.tools.lint.detector.api.Category
import com.android.tools.lint.detector.api.CURRENT_API
import com.android.tools.lint.detector.api.Detector
import com.android.tools.lint.detector.api.Implementation
import com.android.tools.lint.detector.api.Issue
import com.android.tools.lint.detector.api.JavaContext
import com.android.tools.lint.detector.api.Scope
import com.android.tools.lint.detector.api.Severity
import com.android.tools.lint.detector.api.SourceCodeScanner
import com.intellij.psi.PsiMethod
import org.jetbrains.uast.UCallExpression
import org.jetbrains.uast.UElement
import org.jetbrains.uast.UClass
import org.jetbrains.uast.ULambdaExpression
import org.jetbrains.uast.UMethod
import org.jetbrains.uast.UPolyadicExpression

/**
 * 받아쓴 내용(`SensitiveText.expose()`·`DictatedText.expose()` 의 결과)이 로그·예외 메시지·문자열로 가는 자리를 찾는다
 * (D-72 「로그」, D-75 「개인정보」). `expose()` 호출에서 바깥으로 올라가며 다음을 만나면 막는다:
 *
 * 1. 로그 호출: `android.util.Log.*`, `AppLog.*`, `RingLogSink`, `LogWriter`, `println`.
 * 2. 예외 만들기: `Throwable` 을 잇는 클래스의 생성자(`IllegalStateException(…)`), `error`·`require`·`check`·
 *    `requireNotNull`·`checkNotNull`·`TODO`(지연 메시지 람다 `require(x) { … }` 포함).
 * 3. 문자열 만들기: 문자열 틀(`"${x.expose()}"`, 마디 하나짜리도)·문자열 잇기(`+`), `String.plus`, `StringBuilder`·
 *    `Appendable` 의 `append`·`appendLine`·`insert`, `String.format`·`"…".format(…)`.
 *
 * 올라가기는 함수·클래스 경계에서, 람다는 그 람다를 받는 호출이 위 목록이 아니면 거기서 멈춘다.
 *
 * 보지 않는 것(리뷰 몫, android.md 「`HostInfo`·로그」):
 * - 꺼낸 값을 변수에 담은 뒤 그 변수를 로그·예외·문자열에 넣는 것.
 * - 컬렉션을 거쳐 문자열이 되는 것(`listOf(t.expose()).joinToString()`) 같은 일반 함수 인자.
 * - 함수 값(`(String) -> Unit`, 예: `KeyboardController` 의 `log`)으로 받은 로그 출구.
 *
 * 넣는 자리(`commitText`)는 꺼낸 값을 변수로 받거나 그대로 인자로 넘긴다 — 둘 다 막지 않는다.
 */
class SensitiveLogDetector : Detector(), SourceCodeScanner {
    override fun getApplicableMethodNames(): List<String> = listOf("expose")

    override fun visitMethodCall(context: JavaContext, node: UCallExpression, method: PsiMethod) {
        val owner = method.containingClass ?: return
        val sensitive = SENSITIVE.any { context.evaluator.inheritsFrom(owner, it, false) }
        if (!sensitive) return
        var parent: UElement? = node.uastParent
        while (parent != null) {
            when (parent) {
                is UMethod, is UClass -> return
                is ULambdaExpression -> {
                    val call = parent.uastParent as? UCallExpression ?: return
                    sink(context, call)?.let { return report(context, node, it) }
                    return
                }
                is UPolyadicExpression -> if (parent.isString()) return report(context, node, "a string template or concatenation")
                is UCallExpression -> sink(context, parent)?.let { return report(context, node, it) }
            }
            parent = parent.uastParent
        }
    }

    private fun UPolyadicExpression.isString(): Boolean = getExpressionType()?.canonicalText == "java.lang.String"

    /** 그 호출이 내용을 로그·예외·문자열로 내보내는 곳이면 그 이름. */
    private fun sink(context: JavaContext, call: UCallExpression): String? {
        val method = call.resolve() ?: return null
        val cls = method.containingClass ?: return null
        val owner = cls.qualifiedName ?: return null
        val name = method.name
        val evaluator = context.evaluator
        return when {
            owner in LOG_OWNERS -> "a log call"
            name == "println" && (owner.startsWith("kotlin.io.") || owner == "java.io.PrintStream") -> "a log call"
            method.isConstructor && evaluator.inheritsFrom(cls, "java.lang.Throwable", false) -> "an exception message"
            name in PRECONDITIONS && owner.startsWith("kotlin.") -> "an exception message"
            name in APPENDERS && (evaluator.inheritsFrom(cls, "java.lang.Appendable", false) || owner.startsWith("kotlin.text.")) ->
                "a string builder"
            name == "format" && (owner == "java.lang.String" || owner.startsWith("kotlin.text.")) -> "a formatted string"
            name == "plus" && (owner == "java.lang.String" || owner.startsWith("kotlin.") ||
                call.receiverType?.canonicalText == "java.lang.String") -> "a string concatenation"
            else -> null
        }
    }

    private fun report(context: JavaContext, node: UCallExpression, where: String) {
        context.report(
            ISSUE,
            node,
            context.getLocation(node),
            "Dictated content (`expose()`) flows into $where. Log `charLen()` instead.",
        )
    }

    companion object {
        private val SENSITIVE = listOf(
            "dev.talkloft.ffi.SensitiveTextInterface",
            "dev.talkloft.ffi.SensitiveText",
            "dev.talkloft.android.bridge.DictatedText",
        )
        private val LOG_OWNERS = setOf(
            "android.util.Log",
            "dev.talkloft.android.bridge.AppLog",
            "dev.talkloft.android.bridge.RingLogSink",
            "dev.talkloft.android.bridge.LogWriter",
        )
        private val PRECONDITIONS = setOf("error", "require", "check", "requireNotNull", "checkNotNull", "TODO")
        private val APPENDERS = setOf("append", "appendLine", "insert")

        val ISSUE: Issue = Issue.create(
            id = "TalkloftSensitiveLog",
            briefDescription = "Dictated content in a log line, exception or string",
            explanation = """
                Dictated text, selected text and other content cross the FFI as `SensitiveText`/`DictatedText` and must \
                not reach logs, exception messages or built strings (talkloft rule 3, D-72 "Logs"). Log `charLen()` \
                or a code instead.
            """,
            category = Category.SECURITY,
            priority = 9,
            severity = Severity.ERROR,
            implementation = Implementation(SensitiveLogDetector::class.java, Scope.JAVA_FILE_SCOPE),
        )
    }
}

class TalkloftIssueRegistry : IssueRegistry() {
    override val issues: List<Issue> = listOf(SensitiveLogDetector.ISSUE)
    override val api: Int = CURRENT_API
    override val minApi: Int = 14
    override val vendor: Vendor = Vendor(vendorName = "talkloft", identifier = "talkloft-lint")
}
