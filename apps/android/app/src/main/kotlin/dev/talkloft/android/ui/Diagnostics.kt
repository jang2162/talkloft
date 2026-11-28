package dev.talkloft.android.ui

import dev.talkloft.android.bridge.DiagnosticsFile
import java.io.File

/** 진단 정보의 판·빌드 줄(`이름: 값`). */
class DiagnosticsFacts(
    val appVersion: String,
    val versionCode: Long,
    val buildType: String,
    val sdkInt: Int,
    val device: String,
    val coreState: String,
)

/**
 * 진단 정보 한 덩이(D-75 「진단 정보 내보내기」): 판·빌드 정보, 데이터 폴더 상태(파일 이름과 크기), 설정 사본(가림, 데스크톱 진단과
 * 같은 규칙 — ffi `diagnostics_settings`), 메모리의 최근 로그(`LogRing`, 이미 가려진 줄). 받아쓴 내용은 없다(D-24). 시스템 공유
 * 창으로 사람이 고른 곳에 보낸다 — 앱이 파일로 남기지 않는다.
 */
fun diagnosticsReport(
    facts: DiagnosticsFacts,
    dataDir: File,
    settings: List<DiagnosticsFile>?,
    logLines: List<String>,
): String {
    val out = StringBuilder()
    out.appendLine("# talkloft diagnostics (Android)")
    out.appendLine("app_version: ${facts.appVersion} (${facts.versionCode}, ${facts.buildType})")
    out.appendLine("android_sdk: ${facts.sdkInt}")
    out.appendLine("device: ${facts.device}")
    out.appendLine("core: ${facts.coreState}")
    out.appendLine()
    out.appendLine("## data folder")
    val files = dataDir.listFiles()?.sortedBy { it.name }.orEmpty()
    if (files.isEmpty()) out.appendLine("(empty or missing)")
    for (f in files) out.appendLine("${f.name}: ${if (f.isDirectory) "dir" else "${f.length()} bytes"}")
    out.appendLine()
    if (settings == null) {
        out.appendLine("## settings")
        out.appendLine("(unreadable)")
    }
    for (file in settings.orEmpty()) {
        out.appendLine("## settings/${file.name}")
        // 가린 설정 사본(프롬프트 사용자 층이 들 수 있다). 사람이 공유를 고른 때만 꺼낸다.
        val text = file.text.expose()
        out.append(text)
        if (!text.endsWith("\n")) out.appendLine()
        out.appendLine()
    }
    out.appendLine("## log (last ${logLines.size} lines)")
    for (line in logLines) out.appendLine(line)
    return out.toString()
}
