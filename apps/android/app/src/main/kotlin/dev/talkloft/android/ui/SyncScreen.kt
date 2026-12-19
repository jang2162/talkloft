package dev.talkloft.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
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
import dev.talkloft.android.R
import dev.talkloft.android.bridge.SYNC_MIN_PASSPHRASE_CHARS
import dev.talkloft.android.bridge.SyncLinkCode
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.FirstSyncView
import dev.talkloft.ffi.SyncDevicesView
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.SyncRelayBlock
import dev.talkloft.ffi.SyncRelayOfferView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncStatusView
import kotlinx.coroutines.launch

/**
 * 「동기화」(D-71 의 클라이언트 화면 Android 몫, D-75 작업 E). 데스크톱 설정 창 「동기화」(`Sync.tsx`)와 같은 흐름이다: 연결 전에는
 * 「서버에 연결」(QR 읽기·붙여넣기)과 「복구 초대로 되찾기」, 붙은 뒤 연결 흐름(② 몫 → ③ 복구 암호문구(첫 기기만) → ④ 첫 동기화
 * 미리보기·합치기·바꾸기), 그 뒤에는 상태·지금 동기화·몫·기기 목록·새 기기 연결(QR)·복구 암호문구 바꾸기·키 바꾸기·연결 끊기.
 *
 * 연결 코드·초대 링크·복구 암호문구는 화면 상태(`remember`)에만 두고 저장 상태(`rememberSaveable`)·로그에 넣지 않는다. 칸이
 * 있는 동안 창에 `FLAG_SECURE` 가 걸린다([SecretField], [QrImage]). 서버에 묻는 것은 누를 때(연결, 지금 동기화, 기기 목록,
 * 연결 코드)뿐이다(규칙 11). 연결 흐름을 마치지 않고 뒤로 가면 기다림을 풀고 곧 한 번 동기화한다(기본: 합치기).
 */
@Composable
fun SyncScreen(talkloft: Talkloft, env: AppEnv, onBack: () -> Unit) {
    val leave = {
        if (talkloft.syncLeaveFlow()) env.sync.requestSync()
        env.sync.tasks.forget()
        onBack()
    }
    BackHandler(onBack = leave)
    ScreenFrame(stringResource(R.string.screen_sync), leave) {
        Hint(stringResource(R.string.sync_intro))
        SyncEditor(talkloft, env)
        Hint(stringResource(R.string.sync_not_backup))
        Hint(stringResource(R.string.sync_background_delay))
        Hint(stringResource(R.string.help_private_ca))
    }
}

/** 화면 몸통. 첫 실행의 동기화 단계도 쓴다. */
@Composable
fun SyncEditor(talkloft: Talkloft, env: AppEnv, onChanged: () -> Unit = {}) {
    var version by remember { mutableIntStateOf(0) }
    val status = remember(version) { runCatching { talkloft.syncStatus() }.getOrNull() }
    var origin by remember { mutableStateOf(ConnectOrigin.LINK) }
    // 첫 동기화 고르기를 기다리면(연결 직후, 또는 그 사이 화면을 다시 엶) 흐름을 보인다.
    var flow by remember { mutableStateOf(if (status?.firstPending == true) SyncFlow.SCOPES else null) }
    // 연결 흐름에서 릴레이를 쓴 결과와 끊은 결과. 흐름의 단계나 카드가 갈려도, 화면이 다시 만들어져도 남는다.
    val tasks = env.sync.tasks
    val notice by tasks.notice.collectAsState()
    val finished by tasks.finished.collectAsState()
    val refresh: () -> Unit = {
        version++
        env.sync.ensureSchedule()
        onChanged()
    }
    // 화면이 있는 동안 끝난 일만 다시 읽는다. 다시 만들어진 화면은 처음부터 새 상태를 읽는다.
    var seen by remember { mutableIntStateOf(tasks.finished.value) }
    LaunchedEffect(finished) {
        if (finished != seen) {
            seen = finished
            refresh()
        }
    }
    if (status == null) {
        MessageLine(Message(R.string.sync_problem_store), error = true)
        return
    }
    val trouble = keyTrouble(status)
    NoticeLines(notice)
    when {
        status.connection == null -> {
            ConnectCard(talkloft, env) { how ->
                tasks.notice.value = null
                origin = how
                flow = SyncFlow.SCOPES
                refresh()
            }
            RecoverCard(talkloft) { connected ->
                tasks.notice.value = null
                if (connected) {
                    // 복구본은 이미 서버에 있다 — ③ 을 지나지 않는다.
                    origin = ConnectOrigin.LINK
                    flow = SyncFlow.SCOPES
                }
                refresh()
            }
        }
        trouble == KeyTrouble.MISSING -> {
            UnlockCard(talkloft, trouble) { fresh ->
                if (fresh) {
                    origin = ConnectOrigin.LINK
                    flow = SyncFlow.SCOPES
                }
                refresh()
            }
            DisconnectCard(talkloft, env)
        }
        flow != null && status.firstPending -> ConnectFlow(talkloft, env, status, flow!!, origin, refresh) { next ->
            flow = next
            refresh()
        }
        else -> Connected(talkloft, env, status, trouble, refresh)
    }
}

/** 연결 흐름 ①: QR 을 읽거나 초대 링크·연결 코드를 붙여 넣는다. 읽은 글자는 바로 넘기고 남기지 않는다. */
@Composable
private fun ConnectCard(talkloft: Talkloft, env: AppEnv, onConnected: (ConnectOrigin) -> Unit) {
    val scope = rememberCoroutineScope()
    var input by remember { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    fun connect(text: CharSequence) {
        val how = connectOrigin(text)
        busy = true
        message = null
        scope.launch {
            runCatching { talkloft.syncConnect(text) }
                .onSuccess {
                    input = ""
                    onConnected(how)
                }
                .onFailure { message = errorMessage(it) }
            busy = false
        }
    }
    SectionTitle(stringResource(R.string.sync_connect_title))
    Hint(stringResource(R.string.sync_connect_hint))
    if (scanning) {
        QrScanner(env) { text ->
            scanning = false
            connect(text)
        }
    } else {
        OutlinedButton(onClick = { scanning = true }, modifier = Modifier.testTag("sync_scan")) { Text(stringResource(R.string.qr_scan)) }
    }
    SecretField(stringResource(R.string.sync_connect_label), input, tag = "sync_input") { input = it }
    ActionButton(
        stringResource(if (busy) R.string.sync_working else R.string.sync_connect_button),
        tag = "sync_connect",
        enabled = !busy && syncConnectInputOk(input),
    ) { connect(input) }
    MessageLine(message, error = true)
}

/** 「복구 초대로 되찾기」(D-79). 붙었는데 암호문구가 틀리면 연결된 채 키가 없다 — 화면은 「동기화 키 되찾기」로 간다. */
@Composable
private fun RecoverCard(talkloft: Talkloft, onDone: (Boolean) -> Unit) {
    val scope = rememberCoroutineScope()
    var link by remember { mutableStateOf("") }
    var passphrase by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    SectionTitle(stringResource(R.string.sync_recover_title))
    Hint(stringResource(R.string.sync_recover_hint))
    SecretField(stringResource(R.string.sync_recover_link), link, tag = "sync_recover_link") { link = it }
    SecretField(stringResource(R.string.sync_passphrase), passphrase, tag = "sync_recover_passphrase") { passphrase = it }
    ActionButton(
        stringResource(if (busy) R.string.sync_working else R.string.sync_recover_button),
        tag = "sync_recover",
        enabled = !busy && syncRecoveryLinkOk(link) && syncPassphraseOk(passphrase),
    ) {
        busy = true
        message = null
        scope.launch {
            val result = runCatching { talkloft.syncConnectRecovery(link, passphrase) }
            passphrase = ""
            busy = false
            result.onSuccess {
                link = ""
                onDone(true)
            }.onFailure {
                message = errorMessage(it)
                // 붙었는데 암호문구가 틀렸으면 연결된 상태다. 다시 읽어 「동기화 키 되찾기」로 간다.
                if (runCatching { talkloft.syncStatus().connection != null }.getOrDefault(false)) onDone(false)
            }
        }
    }
    MessageLine(message, error = true)
}

/** 「동기화 키 되찾기」(D-79). */
@Composable
private fun UnlockCard(talkloft: Talkloft, trouble: KeyTrouble, onUnlocked: (Boolean) -> Unit) {
    val scope = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    SectionTitle(stringResource(R.string.sync_unlock_title))
    Hint(stringResource(if (trouble == KeyTrouble.CHANGED) R.string.sync_unlock_hint_changed else R.string.sync_unlock_hint_missing))
    SecretField(stringResource(R.string.sync_passphrase), passphrase, tag = "sync_unlock_passphrase") { passphrase = it }
    ActionButton(
        stringResource(if (busy) R.string.sync_working else R.string.sync_unlock_button),
        tag = "sync_unlock",
        enabled = !busy && syncPassphraseOk(passphrase),
    ) {
        busy = true
        scope.launch {
            val result = runCatching { talkloft.syncRecoverKey(passphrase) }
            passphrase = ""
            busy = false
            result.onSuccess {
                failed = false
                message = Message(R.string.sync_unlock_done)
                onUnlocked(it.fresh)
            }.onFailure {
                failed = true
                message = errorMessage(it)
            }
        }
    }
    MessageLine(message, error = failed)
}

/** 연결 흐름 ②~④. */
@Composable
private fun ConnectFlow(
    talkloft: Talkloft,
    env: AppEnv,
    status: SyncStatusView,
    step: SyncFlow,
    origin: ConnectOrigin,
    refresh: () -> Unit,
    onStep: (SyncFlow?) -> Unit,
) {
    when (step) {
        SyncFlow.SCOPES -> {
            ScopeList(talkloft, status, refresh, title = R.string.sync_scopes_title, hint = R.string.sync_scopes_hint)
            RelayOfferStep(talkloft, env.sync.tasks) { onStep(stepAfterScopes(origin)) }
        }
        SyncFlow.RECOVERY -> RecoveryForm(
            talkloft,
            title = R.string.sync_recovery_title,
            hint = R.string.sync_recovery_hint,
            skippable = true,
        ) { onStep(SyncFlow.FIRST) }
        SyncFlow.FIRST -> FirstSync(talkloft) { onStep(null) }
    }
}

/**
 * ② 끝의 「이 서버의 릴레이도 쓰기」와 「다음」(D-91). 「다음」을 눌러야 릴레이를 쓴다(규칙 6). 묻지 못했거나 잇지 못해도
 * 동기화 연결은 남고 다음으로 간다.
 */
@Composable
private fun RelayOfferStep(talkloft: Talkloft, tasks: SyncTasks, onNext: () -> Unit) {
    val scope = rememberCoroutineScope()
    // 묻는 중에는 `null`. 묻지 못해도 동기화 연결은 잇는다.
    var asked by remember { mutableStateOf<Result<SyncRelayOfferView?>?>(null) }
    var choice by remember { mutableStateOf<Boolean?>(null) }
    val busy by tasks.busy.collectAsState()
    LaunchedEffect(Unit) { asked = runCatching { talkloft.syncRelayOffer() } }
    val shown = asked?.getOrNull()?.takeIf { !it.alreadyUsed }
    val wanted = shown != null && (choice ?: shown.preselected)
    if (shown != null) {
        SectionTitle(stringResource(R.string.sync_relay_title))
        SwitchRow(stringResource(R.string.sync_relay_choose), wanted, tag = "sync_use_relay_choice") { choice = it }
        PipelineDisclosureCard(shown.disclosure)
    }
    when {
        asked == null -> Hint(stringResource(R.string.sync_relay_asking))
        asked?.isFailure == true -> Hint(stringResource(R.string.sync_relay_offer_failed))
    }
    ActionButton(stringResource(if (busy) R.string.sync_relay_using else R.string.sync_next), tag = "sync_next", enabled = !busy) {
        if (!wanted) {
            onNext()
            return@ActionButton
        }
        val used = tasks.run {
            runCatching { talkloft.syncUseRelay(talkloft.pipelineSettings().relay ?: "home") }
                .onSuccess {
                    tasks.notice.value =
                        Notice(listOf(Message(R.string.sync_relay_connected)) + relayUsedMessages(it), error = false)
                }
                .onFailure {
                    tasks.notice.value =
                        Notice(listOf(Message(R.string.sync_relay_only_failed)) + relayFailureMessages(it), error = true)
                }
        }
        scope.launch {
            used.join()
            onNext()
        }
    }
}

/** 연결 흐름 ④: 서버 값과 이 기기 값을 견준 수를 보이고 합치기·바꾸기를 고른다. 기본은 합치기다. */
@Composable
private fun FirstSync(talkloft: Talkloft, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var preview by remember { mutableStateOf<FirstSyncView?>(null) }
    var message by remember { mutableStateOf<Message?>(null) }
    var mode by remember { mutableStateOf(FirstSyncMode.MERGE) }
    var busy by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    LaunchedEffect(attempt) {
        runCatching { talkloft.syncPreviewFirst() }
            .onSuccess { preview = it; message = null }
            .onFailure { message = errorMessage(it) }
    }
    SectionTitle(stringResource(R.string.sync_first_title))
    val p = preview
    if (p == null) {
        if (message == null) Hint(stringResource(R.string.checking))
        MessageLine(message, error = true)
        if (message != null) OutlinedButton(onClick = { attempt++ }, modifier = Modifier.testTag("sync_preview_retry")) {
            Text(stringResource(R.string.relay_check))
        }
        return
    }
    val empty = p.serverRows == 0u
    Hint(stringResource(if (empty) R.string.sync_first_empty else R.string.sync_first_hint))
    if (!empty) {
        Choice(
            listOf(FirstSyncMode.MERGE, FirstSyncMode.REPLACE),
            mode,
            label = { stringResource(if (it == FirstSyncMode.MERGE) R.string.sync_merge else R.string.sync_replace) },
            tag = { "sync_mode_${it.name.lowercase()}" },
        ) { mode = it }
        val lines = if (mode == FirstSyncMode.MERGE) p.merge else p.replace
        for (line in lines) {
            val parts = firstSyncParts(line).map { stringResource(it.resId, *it.args) }
            Hint(stringResource(R.string.sync_line, stringResource(scopeName(line.scope)), parts.joinToString(", ")))
        }
        if (mode == FirstSyncMode.REPLACE) Hint(stringResource(R.string.sync_replace_keeps_language))
        if (mode == FirstSyncMode.MERGE && p.languageHideAtRisk) MessageLine(Message(R.string.sync_language_hide_at_risk), error = true)
    }
    ActionButton(stringResource(if (busy) R.string.sync_working else R.string.sync_first_start), tag = "sync_first", enabled = !busy) {
        busy = true
        scope.launch {
            runCatching { talkloft.syncFirst(if (empty) FirstSyncMode.MERGE else mode) }
                .onSuccess { onDone() }
                .onFailure { message = errorMessage(it) }
            busy = false
        }
    }
    MessageLine(message, error = true)
}

/** 몫별 켜짐·꺼짐과 보류 사유. 기록 몫은 처음에 꺼져 있고, 켤 때 대가 문장(D-71 「대가」)을 읽고 한 번 더 누른다. */
@Composable
private fun ScopeList(talkloft: Talkloft, status: SyncStatusView, refresh: () -> Unit, title: Int, hint: Int? = null) {
    val scope = rememberCoroutineScope()
    var message by remember { mutableStateOf<Message?>(null) }
    var confirmHistory by remember { mutableStateOf(false) }
    fun set(s: SyncScope, on: Boolean) {
        scope.launch {
            runCatching { talkloft.syncSetScope(s, on) }
                .onSuccess { message = null; refresh() }
                .onFailure { message = errorMessage(it) }
        }
    }
    SectionTitle(stringResource(title))
    if (hint != null) Hint(stringResource(hint))
    for (row in status.scopes) {
        Column(Modifier.testTag("sync_scope_${row.scope.name.lowercase()}")) {
            SwitchRow(stringResource(scopeName(row.scope)), row.enabled, tag = "sync_switch_${row.scope.name.lowercase()}") { on ->
                if (row.scope == SyncScope.HISTORY && on) confirmHistory = true else set(row.scope, on)
            }
            Hint(stringResource(scopeHint(row.scope)))
            heldNote(row)?.let { note ->
                MessageLine(note.message, error = true)
                for (d in note.details) Hint(d)
            }
            if (row.scope == SyncScope.HISTORY) {
                Hint(stringResource(R.string.sync_history_cost))
                if (confirmHistory && !row.enabled) {
                    Text(stringResource(R.string.sync_history_confirm), modifier = Modifier.testTag("sync_history_confirm"))
                    Row {
                        ActionButton(stringResource(R.string.sync_history_turn_on), tag = "sync_history_on") {
                            confirmHistory = false
                            set(SyncScope.HISTORY, true)
                        }
                        TextButton(onClick = { confirmHistory = false }, modifier = Modifier.testTag("sync_history_keep")) {
                            Text(stringResource(R.string.sync_keep))
                        }
                    }
                }
            }
        }
    }
    Hint(stringResource(R.string.sync_not_synced))
    MessageLine(message, error = true)
}

/** 연결 흐름 ③과 「복구 암호문구 바꾸기」. 암호문구는 이 칸에만 있고 바로 넘긴 뒤 비운다. */
@Composable
private fun RecoveryForm(talkloft: Talkloft, title: Int, hint: Int, skippable: Boolean, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var value by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    SectionTitle(stringResource(title))
    Hint(stringResource(hint))
    SecretField(stringResource(R.string.sync_passphrase), value, tag = "sync_recovery_passphrase") { value = it }
    if (value.isNotEmpty() && !syncPassphraseOk(value)) Hint(stringResource(R.string.sync_recovery_too_short, SYNC_MIN_PASSPHRASE_CHARS))
    Row {
        ActionButton(stringResource(R.string.sync_recovery_save), tag = "sync_recovery_save", enabled = !busy && syncPassphraseOk(value)) {
            busy = true
            scope.launch {
                runCatching { talkloft.syncSetRecovery(value) }
                    .onSuccess {
                        value = ""
                        failed = false
                        message = Message(R.string.sync_recovery_saved)
                        onDone()
                    }
                    .onFailure { failed = true; message = errorMessage(it) }
                busy = false
            }
        }
        if (skippable) {
            TextButton(onClick = { value = ""; onDone() }, enabled = !busy, modifier = Modifier.testTag("sync_recovery_skip")) {
                Text(stringResource(R.string.sync_recovery_skip))
            }
        }
    }
    MessageLine(message, error = failed)
}

/** 연결 뒤. */
@Composable
private fun Connected(
    talkloft: Talkloft,
    env: AppEnv,
    status: SyncStatusView,
    trouble: KeyTrouble?,
    refresh: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    if (trouble != null) UnlockCard(talkloft, trouble) { refresh() }
    SectionTitle(stringResource(R.string.sync_status_title))
    Text(stringResource(R.string.sync_status_server, status.connection?.serverUrl.orEmpty()), modifier = Modifier.testTag("sync_server"))
    val last = status.lastSyncedAtMs?.let(::formatTime) ?: stringResource(R.string.sync_status_never)
    Text(stringResource(R.string.sync_status_last, last), modifier = Modifier.testTag("sync_last"))
    Text(stringResource(R.string.sync_status_pending, status.pending.toInt()), modifier = Modifier.testTag("sync_pending"))
    val held = status.scopes.count { it.held != null }
    if (held > 0) Text(stringResource(R.string.sync_status_held, held), modifier = Modifier.testTag("sync_held"))
    if (status.overwritten.isNotEmpty()) {
        val parts = status.overwritten.map { stringResource(R.string.sync_overwritten_part, stringResource(scopeName(it.scope)), it.count.toInt()) }
        Hint(stringResource(R.string.sync_overwritten, parts.joinToString(", ")))
    }
    if (status.rotating) Hint(stringResource(R.string.sync_rotating))
    status.lastError?.let { e ->
        val problem = syncProblemMessage(e.problem)
        MessageLine(Message(R.string.sync_last_error, stringResource(problem.resId)), error = true)
    }
    ActionButton(
        stringResource(if (busy || status.running) R.string.sync_running else R.string.sync_now),
        tag = "sync_now",
        enabled = !busy && !status.running,
    ) {
        busy = true
        message = null
        scope.launch {
            runCatching { talkloft.syncNow() }
                .onSuccess { failed = false; message = Message(R.string.sync_done) }
                .onFailure { failed = true; message = errorMessage(it) }
            busy = false
            refresh()
        }
    }
    MessageLine(message, error = failed)
    ScopeList(talkloft, status, refresh, title = R.string.sync_scopes_title)
    Devices(talkloft)
    LinkDevice(talkloft, env)
    RecoveryForm(talkloft, title = R.string.sync_recovery_change_title, hint = R.string.sync_recovery_change_hint, skippable = false) {}
    RotateKey(talkloft, refresh)
    DisconnectCard(talkloft, env)
}

/** 기기 목록. 서버에 묻는 일이라 누를 때만 읽는다. */
@Composable
private fun Devices(talkloft: Talkloft) {
    val scope = rememberCoroutineScope()
    var list by remember { mutableStateOf<SyncDevicesView?>(null) }
    var message by remember { mutableStateOf<Message?>(null) }
    fun load() {
        scope.launch {
            runCatching { talkloft.syncDevices() }
                .onSuccess { list = it; message = null }
                .onFailure { message = errorMessage(it) }
        }
    }
    SectionTitle(stringResource(R.string.sync_devices_title))
    Hint(stringResource(R.string.sync_devices_revoke_hint))
    Hint(stringResource(R.string.sync_devices_relay_note))
    val l = list
    if (l == null) {
        OutlinedButton(onClick = ::load, modifier = Modifier.testTag("sync_devices_load")) { Text(stringResource(R.string.sync_devices_load)) }
    } else if (l.devices.isEmpty()) {
        Hint(stringResource(R.string.sync_devices_empty))
    } else {
        for (d in l.devices) {
            Column(Modifier.testTag("sync_device_${d.deviceId}")) {
                Text(if (d.thisDevice) stringResource(R.string.sync_devices_this, d.name) else d.name)
                Hint(stringResource(R.string.sync_devices_last_seen, formatTime(d.lastSeenAtMs)))
                if (!d.thisDevice) {
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                runCatching { talkloft.syncRevoke(d.deviceId) }
                                    .onSuccess { load() }
                                    .onFailure { message = errorMessage(it) }
                            }
                        },
                        modifier = Modifier.testTag("sync_revoke_${d.deviceId}"),
                    ) { Text(stringResource(R.string.sync_devices_revoke)) }
                }
            }
        }
        if (l.revokedSinceKeyChange > 0u) {
            MessageLine(Message(R.string.sync_devices_rotate_advice, l.revokedSinceKeyChange.toInt()), error = true)
        }
    }
    MessageLine(message, error = true)
}

/**
 * 「새 기기 연결」: 연결 코드(10분, 한 번)를 QR 로 그리고 복사할 수 있게 한다. 코드는 이 구성의 `remember` 에만 있고, 「숨기기」나
 * 화면을 떠나면 사라진다. 복사는 민감 표시와 함께 올리고 1분 뒤 아직 그 코드면 지운다([dev.talkloft.android.sync.LinkCodeClipboard]).
 */
@Composable
private fun LinkDevice(talkloft: Talkloft, env: AppEnv) {
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf<SyncLinkCode?>(null) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    SectionTitle(stringResource(R.string.sync_link_title))
    Hint(stringResource(R.string.sync_link_hint))
    val c = code
    if (c == null) {
        ActionButton(stringResource(R.string.sync_link_create), tag = "sync_link_create") {
            scope.launch {
                runCatching { talkloft.syncLinkCode() }
                    .onSuccess { code = it; message = null }
                    .onFailure { failed = true; message = errorMessage(it) }
            }
        }
    } else {
        QrImage(c.code.expose())
        Hint(stringResource(R.string.sync_link_expires, formatTime(c.expiresAtMs)))
        Row {
            ActionButton(stringResource(R.string.sync_link_copy), tag = "sync_link_copy") {
                env.sync.copyLinkCode(c.code.expose())
                failed = false
                message = Message(R.string.sync_link_copied)
            }
            TextButton(onClick = { code = null; message = null }, modifier = Modifier.testTag("sync_link_hide")) {
                Text(stringResource(R.string.sync_link_hide))
            }
        }
    }
    MessageLine(message, error = failed)
}

/** 「동기화 키 바꾸기」(D-79). 암호문구 없이 바꾸려면 따로 골라야 하고, 화면 안에서 한 번 더 묻는다. */
@Composable
private fun RotateKey(talkloft: Talkloft, refresh: () -> Unit) {
    val scope = rememberCoroutineScope()
    var passphrase by remember { mutableStateOf("") }
    var noRecovery by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var messages by remember { mutableStateOf<List<Message>>(emptyList()) }
    var failed by remember { mutableStateOf(false) }
    SectionTitle(stringResource(R.string.sync_rotate_title))
    Hint(stringResource(R.string.sync_rotate_hint))
    Hint(stringResource(R.string.sync_rotate_warn))
    if (!noRecovery) {
        SecretField(stringResource(R.string.sync_rotate_passphrase), passphrase, tag = "sync_rotate_passphrase") { passphrase = it }
        Hint(stringResource(R.string.sync_rotate_passphrase_hint))
    }
    SwitchRow(stringResource(R.string.sync_rotate_no_recovery), noRecovery, tag = "sync_rotate_no_recovery") {
        noRecovery = it
        if (it) passphrase = ""
    }
    val ready = noRecovery || syncPassphraseOk(passphrase)
    if (!confirming) {
        OutlinedButton(onClick = { confirming = true }, enabled = ready && !busy, modifier = Modifier.testTag("sync_rotate")) {
            Text(stringResource(R.string.sync_rotate_button))
        }
    } else {
        Text(stringResource(R.string.sync_rotate_confirm))
        Row {
            ActionButton(stringResource(if (busy) R.string.sync_working else R.string.sync_rotate_yes), tag = "sync_rotate_yes", enabled = !busy) {
                busy = true
                scope.launch {
                    val result = runCatching { talkloft.syncRotateKey(if (noRecovery) null else passphrase) }
                    passphrase = ""
                    busy = false
                    confirming = false
                    result.onSuccess { r ->
                        failed = false
                        messages = buildList {
                            add(Message(R.string.sync_rotate_done, r.keyVersion.toInt()))
                            if (!r.recoverySet) add(Message(R.string.sync_rotate_done_no_recovery))
                            if (r.syncProblem != null) add(Message(R.string.sync_rotate_sync_failed))
                        }
                        refresh()
                    }.onFailure { failed = true; messages = listOf(errorMessage(it)) }
                }
            }
            TextButton(onClick = { confirming = false }, modifier = Modifier.testTag("sync_rotate_no")) { Text(stringResource(R.string.sync_keep)) }
        }
    }
    for (m in messages) MessageLine(m, error = failed)
}

/**
 * 「연결 끊기」. 끊으면 주기 작업도 지운다([AppEnv.sync] 의 `ensureSchedule`). 같은 기기 토큰의 릴레이는 함께 끊기고, 못 끊으면
 * 까닭을 보이고 「그래도 끊기」를 받는다(D-91). 끊기는 화면보다 오래 사는 [SyncTasks] 에서 돈다. 어느 결과든 화면이 상태를
 * 다시 읽는다 — 실패해도 host 가 연결을 먼저 지웠거나 릴레이 일부를 끊었을 수 있다. 그러면 이 카드가 사라질 수 있어 결과
 * 문구는 화면 위의 알림이 된다.
 */
@Composable
private fun DisconnectCard(talkloft: Talkloft, env: AppEnv) {
    val scope = rememberCoroutineScope()
    val tasks = env.sync.tasks
    var confirming by remember { mutableStateOf(false) }
    // 함께 끊기는 릴레이. 읽기 전에는 `null` 이고, 목록이나 그 오류가 올 때까지 「끊기」를 잠근다.
    var shared by remember { mutableStateOf<List<String>?>(null) }
    var sharedError by remember { mutableStateOf<Message?>(null) }
    val blocked by tasks.blocked.collectAsState()
    val busy by tasks.busy.collectAsState()
    fun ask() {
        confirming = true
        shared = null
        sharedError = null
        scope.launch {
            runCatching { talkloft.syncSharedRelays() }
                .onSuccess { shared = it }
                .onFailure { sharedError = errorMessage(it) }
        }
    }
    fun disconnect(force: Boolean) {
        tasks.blocked.value = null
        tasks.run {
            runCatching { talkloft.syncDisconnect(force) }
                .onSuccess { result ->
                    when (result) {
                        is SyncDisconnectView.Disconnected -> {
                            val lines = buildList {
                                add(
                                    Message(
                                        if (result.revoked) R.string.sync_disconnect_done else R.string.sync_disconnect_done_not_revoked,
                                    ),
                                )
                                if (force) add(Message(R.string.sync_disconnect_token_may_remain))
                            }
                            tasks.notice.value = Notice(lines, error = false)
                        }
                        is SyncDisconnectView.RelayBlocked -> tasks.blocked.value = result.cause
                        is SyncDisconnectView.SyncFailed -> tasks.notice.value = Notice(
                            listOf(
                                syncProblemMessage(result.code),
                                Message(R.string.sync_disconnect_sync_failed, result.relays.joinToString(", ")),
                            ),
                            error = true,
                        )
                    }
                }
                .onFailure { tasks.notice.value = Notice(listOf(errorMessage(it)), error = true) }
            env.sync.ensureSchedule()
            confirming = false
        }
    }
    SectionTitle(stringResource(R.string.sync_disconnect_title))
    Hint(stringResource(R.string.sync_disconnect_hint))
    val cause = blocked
    if (cause != null) {
        MessageLine(
            Message(if (cause == SyncRelayBlock.SECRET) R.string.sync_disconnect_blocked_secret else R.string.sync_disconnect_blocked_settings),
            error = true,
        )
        Hint(stringResource(R.string.sync_disconnect_blocked_hint))
        Row {
            ActionButton(stringResource(R.string.sync_disconnect_force), tag = "sync_disconnect_force", enabled = !busy) {
                disconnect(force = true)
            }
            TextButton(onClick = { tasks.blocked.value = null }, enabled = !busy) { Text(stringResource(R.string.sync_keep)) }
        }
    } else if (!confirming) {
        OutlinedButton(onClick = ::ask, modifier = Modifier.testTag("sync_disconnect")) {
            Text(stringResource(R.string.sync_disconnect_title))
        }
    } else {
        shared?.takeIf { it.isNotEmpty() }?.let { Hint(stringResource(R.string.sync_disconnect_shared, it.joinToString(", "))) }
        sharedError?.let {
            Hint(stringResource(R.string.sync_disconnect_shared_unknown, stringResource(it.resId, *it.args)))
        }
        Text(stringResource(R.string.sync_disconnect_confirm))
        Row {
            val known = shared != null || sharedError != null
            ActionButton(stringResource(R.string.sync_disconnect_title), tag = "sync_disconnect_yes", enabled = !busy && known) {
                disconnect(force = false)
            }
            TextButton(onClick = { confirming = false }, modifier = Modifier.testTag("sync_disconnect_no")) { Text(stringResource(R.string.sync_keep)) }
        }
    }
}
