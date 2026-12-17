package dev.talkloft.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.talkloft.android.R
import dev.talkloft.android.bridge.HistoryDetail
import dev.talkloft.android.bridge.HistoryEntry
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.SettingValue
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date

private const val HISTORY_PAGE = 200

fun formatTime(ms: Long): String = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT).format(Date(ms))

/**
 * 기록(D-75 「기록」): 최근 받아쓰기(최종 글·앱·시각·상태), `history.enabled`·`retention_days` 칸. 받아쓴 글은 화면에 그리는 자리에서만
 * 꺼내고 저장 상태·로그에 남기지 않는다.
 */
@Composable
fun HistoryScreen(talkloft: Talkloft, onBack: () -> Unit, onOpen: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    var entries by remember { mutableStateOf<List<HistoryEntry>?>(null) }
    var message by remember { mutableStateOf<Message?>(null) }
    LaunchedEffect(version) {
        runCatching { talkloft.history(HISTORY_PAGE) }.onSuccess { entries = it }.onFailure { message = errorMessage(it) }
    }
    val settings = remember(version) { runCatching { talkloft.deviceSettings() }.getOrNull() }
    var retention by remember(version) { mutableStateOf(settings?.historyRetentionDays?.toString().orEmpty()) }
    ScreenFrame(stringResource(R.string.screen_history), onBack) {
        if (settings != null) {
            SwitchRow(stringResource(R.string.hist_enabled), settings.historyEnabled, tag = "hist_enabled") { on ->
                scope.launch {
                    runCatching {
                        if (on) talkloft.removeSetting("history.enabled") else talkloft.setSetting("history.enabled", SettingValue.Bool(false))
                    }.onSuccess { version++ }.onFailure { message = errorMessage(it) }
                }
            }
            Row {
                TextRow(stringResource(R.string.hist_retention), retention, tag = "hist_retention", keyboard = KeyboardType.Number) { retention = it.filter(Char::isDigit) }
            }
            ActionButton(stringResource(R.string.action_save), tag = "hist_retention_save", enabled = retention != (settings.historyRetentionDays?.toString().orEmpty())) {
                scope.launch {
                    runCatching {
                        val days = retention.toLongOrNull()
                        if (days == null) talkloft.removeSetting("history.retention_days")
                        else talkloft.setSetting("history.retention_days", SettingValue.Integer(days))
                    }.onSuccess { message = Message(R.string.saved); version++ }.onFailure { message = errorMessage(it) }
                }
            }
            Hint(stringResource(R.string.hist_retention_hint))
        }
        MessageLine(message)
        val list = entries
        when {
            list == null -> Hint(stringResource(R.string.home_checking))
            list.isEmpty() -> Hint(stringResource(R.string.hist_empty))
            else -> for (e in list) HistoryRow(e) { onOpen(e.id) }
        }
    }
}

@Composable
private fun HistoryRow(e: HistoryEntry, onClick: () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 8.dp)
            .testTag("hist_row_${e.id}"),
    ) {
        Text(e.text?.expose() ?: stringResource(R.string.hist_no_text), maxLines = 2, overflow = TextOverflow.Ellipsis)
        Hint(
            listOfNotNull(formatTime(e.createdAtMs), e.appId, stringResource(historyStatusText(e.status)))
                .joinToString(" · ") + if (e.corrected) " · " + stringResource(R.string.hist_corrected) else "",
        )
    }
    HorizontalDivider()
}

/** 한 발화: 원문·최종본·고친 글·쓴 제공자, 복사(사람이 누를 때만 클립보드), 지우기, 고치기(수정 로그). */
@Composable
fun HistoryItemScreen(talkloft: Talkloft, env: AppEnv, id: String, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    var detail by remember { mutableStateOf<HistoryDetail?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(version) {
        runCatching { talkloft.historyDetail(id) }
            .onSuccess { detail = it }
            .onFailure { failed = true; message = errorMessage(it) }
        loaded = true
    }
    ScreenFrame(stringResource(R.string.screen_history_item), onBack) {
        val d = detail
        if (d == null) {
            if (loaded) Hint(stringResource(R.string.hist_gone))
            MessageLine(message, error = failed)
            return@ScreenFrame
        }
        // 고칠 글은 화면 상태에만 둔다(저장 상태에 넣지 않는다).
        var edit by remember(d) { mutableStateOf<String?>(null) }
        var deleting by remember { mutableStateOf(false) }
        Hint(listOfNotNull(formatTime(d.entry.createdAtMs), d.entry.appId, stringResource(historyStatusText(d.entry.status))).joinToString(" · "))
        SectionTitle(stringResource(R.string.hist_result))
        Text(d.entry.text?.expose() ?: stringResource(R.string.hist_no_text), modifier = Modifier.testTag("hist_text"))
        d.rawText?.let {
            SectionTitle(stringResource(R.string.hist_raw))
            Text(it.expose(), modifier = Modifier.testTag("hist_raw"))
        }
        if (d.correctedText != null) {
            d.finalText?.let {
                SectionTitle(stringResource(R.string.hist_final))
                Text(it.expose())
            }
        }
        Hint(
            stringResource(
                R.string.hist_providers,
                listOfNotNull(d.sttProvider, d.sttModel).joinToString(" "),
                listOfNotNull(d.llmProvider, d.llmModel).joinToString(" ").ifEmpty { "-" },
            ),
        )
        Row {
            OutlinedButton(
                onClick = {
                    d.entry.text?.let { env.device.copySensitive(it.expose()) }
                    failed = false
                    message = Message(R.string.hist_copied)
                },
                enabled = d.entry.text != null,
                modifier = Modifier.testTag("hist_copy"),
            ) { Text(stringResource(R.string.hist_copy)) }
            OutlinedButton(onClick = { edit = d.entry.text?.expose().orEmpty() }, modifier = Modifier.testTag("hist_fix")) {
                Text(stringResource(R.string.hist_fix))
            }
            OutlinedButton(onClick = { deleting = true }, enabled = !deleting, modifier = Modifier.testTag("hist_delete")) {
                Text(stringResource(R.string.action_remove))
            }
        }
        // 지운 발화는 되돌릴 수 없다 — 확인을 거친다.
        if (deleting) {
            ConfirmLine(
                stringResource(R.string.hist_delete_confirm),
                stringResource(R.string.action_remove),
                tag = "hist_delete",
                onConfirm = {
                    deleting = false
                    scope.launch {
                        runCatching { talkloft.deleteHistory(id) }
                            .onSuccess { onBack() }
                            .onFailure { failed = true; message = errorMessage(it) }
                    }
                },
                onCancel = { deleting = false },
            )
        }
        val text = edit
        if (text != null) {
            OutlinedTextField(value = text, onValueChange = { edit = it }, modifier = Modifier.fillMaxWidth().testTag("hist_edit"))
            ActionButton(stringResource(R.string.action_save), tag = "hist_save") {
                scope.launch {
                    runCatching { talkloft.saveCorrection(id, text) }
                        .onSuccess { changed ->
                            failed = false
                            message = Message(if (changed) R.string.hist_fixed else R.string.hist_unchanged)
                            edit = null
                            version++
                        }
                        .onFailure { failed = true; message = errorMessage(it) }
                }
            }
        }
        MessageLine(message, error = failed)
    }
}
