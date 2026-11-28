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
import org.jetbrains.uast.UExpression
import org.jetbrains.uast.UPolyadicExpression
import org.jetbrains.uast.visitor.AbstractUastVisitor

/**
 * 받아쓴 내용(`SensitiveText.expose()`·`DictatedText.expose()` 의 결과)이 로그로 가는 자리를 찾는다(D-72 「로그」,
 * D-75 「개인정보」). 두 꼴을 본다:
 *
 * 1. 로그 호출(`android.util.Log.*`, `AppLog.*`, `RingLogSink.log`, `println`)의 인자 안에 `expose()` 호출이 있다.
 * 2. `expose()` 호출이 문자열 틀(`"…${x.expose()}…"`)이나 문자열 잇기(`"…" + x.expose()`) 안에 있다 — 로그 줄·예외
 *    메시지는 거의 늘 이 꼴로 만들어진다. 넣는 자리(`commitText`)는 꺼낸 값을 변수로 받아 쓴다.
 *
 * 보지 않는 것: 꺼낸 값을 변수에 담은 뒤 그 변수를 로그에 넣는 것, 함수 값(`(String) -> Unit`)으로 받은 로그 출구.
 * 그 둘은 리뷰가 본다(android.md 「`HostInfo`·로그」).
 */
class SensitiveLogDetector : Detector(), SourceCodeScanner {
    override fun getApplicableMethodNames(): List<String> = listOf("expose")

    override fun visitMethodCall(context: JavaContext, node: UCallExpression, method: PsiMethod) {
        val owner = method.containingClass ?: return
        val sensitive = SENSITIVE.any { context.evaluator.inheritsFrom(owner, it, false) }
        if (!sensitive) return
        var parent: UElement? = node.uastParent
        while (parent != null) {
            when {
                parent is UPolyadicExpression && parent.isString() -> return report(context, node, "a string template or concatenation")
                parent is UCallExpression && isLogCall(context, parent) -> return report(context, node, "a log call")
            }
            parent = parent.uastParent
        }
    }

    private fun UPolyadicExpression.isString(): Boolean =
        getExpressionType()?.canonicalText == "java.lang.String" && operands.size > 1

    private fun isLogCall(context: JavaContext, call: UCallExpression): Boolean {
        val method = call.resolve() ?: return false
        val owner = method.containingClass?.qualifiedName ?: return false
        return owner in LOG_OWNERS || (method.name == "println" && owner in PRINT_OWNERS)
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
        private val PRINT_OWNERS = setOf("kotlin.io.ConsoleKt", "java.io.PrintStream")

        val ISSUE: Issue = Issue.create(
            id = "TalkloftSensitiveLog",
            briefDescription = "Dictated content in a log line",
            explanation = """
                Dictated text, selected text and other content cross the FFI as `SensitiveText`/`DictatedText` and must \
                not reach logs, exception messages or string templates (talkloft rule 3, D-72 "Logs"). Log `charLen()` \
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
