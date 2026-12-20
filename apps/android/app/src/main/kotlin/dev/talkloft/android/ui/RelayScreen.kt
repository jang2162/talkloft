package dev.talkloft.android.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.RelayCheckView
import dev.talkloft.ffi.RelayDestinationView
import dev.talkloft.ffi.RelayUpstreamRole
import dev.talkloft.ffi.RelayUpstreamStatus
import dev.talkloft.ffi.RelayUseView
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SyncRelayOfferView
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.launch

/**
 * 릴레이(D-74 「기기 쪽 설정과 화면」의 Android 몫): QR 로 연결(또는 연결 링크 붙여넣기), 연결한 뒤 같은 화면에서 「통합 처리로
 * 받아쓰기」(기본 켜짐)를 사람이 확인해야 `pipeline.mode: integrated` 를 쓴다(D-27). 연결 확인·업스트림 상태는 화면을 연 때 한
 * 번(규칙 11), 전송 표시(`PipelineDisclosure`), 연결 끊기.
 */
@Composable
fun RelayScreen(talkloft: Talkloft, env: AppEnv, onBack: () -> Unit) {
    ScreenFrame(stringResource(R.string.screen_relay), onBack) {
        RelayEditor(talkloft, env)
        Hint(stringResource(R.string.help_private_ca))
    }
}

/** [onChanged] 는 받아쓸 수 있는가가 바뀌었을 수 있는 쓰기(연결 뒤 「확인」, 통합 처리 켜기·끄기, 연결 끊기)가 성공한 뒤마다 부른다. */
@Composable
fun RelayEditor(talkloft: Talkloft, env: AppEnv, onChanged: () -> Unit = {}) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val pipeline = remember(version) { talkloft.pipelineSettings() }
    var check by remember { mutableStateOf<RelayCheckView?>(null) }
    var checkMessage by remember { mutableStateOf<Message?>(null) }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    /** 방금 연결해 「통합 처리로 받아쓰기」 확인을 기다린다. */
    var confirming by remember { mutableStateOf(false) }
    var integratedChoice by remember { mutableStateOf(true) }
    /** 연결한 결과(지운 키, 옛 릴레이 해제 부탁). */
    var notice by remember { mutableStateOf<Notice?>(null) }
    val active = pipeline.relay?.takeIf { id -> pipeline.relays.any { it.id == id } }
    val syncConnected = remember(version) { runCatching { talkloft.syncStatus().connection != null }.getOrDefault(false) }
    /** 동기화와 같은 기기 토큰을 쓰는 릴레이. 읽기 전에는 `null`. */
    var shared by remember { mutableStateOf<List<String>?>(null) }
    /** 동기화 서버의 릴레이를 쓰는 중인가. 묻기 전에는 `null`. 네트워크를 쓰지 않는다. */
    var inUse by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(version) {
        inUse = if (syncConnected) runCatching { talkloft.syncRelayInUse() }.getOrDefault(false) else null
        // 읽지 못하면 `null`(모름) — 빈 목록으로 보면 「같은 릴레이 없음」이 된다.
        shared = if (syncConnected) runCatching { talkloft.syncSharedRelays().relays }.getOrNull() else null
    }
    fun changed() {
        check = null
        version++
        onChanged()
    }

    suspend fun runCheck(id: String) {
        checkMessage = Message(R.string.checking)
        runCatching { talkloft.checkRelay(id) }
            .onSuccess { check = it; checkMessage = Message(if (it.readsBundle) R.string.relay_check_ok else R.string.relay_check_old) }
            .onFailure { check = null; checkMessage = errorMessage(it) }
    }
    // 화면을 연 때 한 번(규칙 11).
    LaunchedEffect(active) { if (active != null && !confirming) runCheck(active) }
    NoticeLines(notice)

    if (confirming && active != null) {
        SectionTitle(stringResource(R.string.relay_connected, active))
        SwitchRow(stringResource(R.string.relay_integrated), integratedChoice, tag = "relay_integrated_choice") { integratedChoice = it }
        Hint(stringResource(R.string.relay_integrated_hint))
        Hint(stringResource(R.string.relay_side_effect_synced))
        ActionButton(stringResource(R.string.action_confirm), tag = "relay_confirm") {
            scope.launch {
                runCatching {
                    if (integratedChoice && pipeline.mode != "integrated") talkloft.setSetting("pipeline.mode", SettingValue.Text("integrated"))
                }.onSuccess {
                    confirming = false
                    failed = false
                    message = Message(R.string.saved)
                    version++
                    onChanged()
                }.onFailure { failed = true; message = errorMessage(it) }
            }
        }
        MessageLine(message, error = failed)
        return
    }

    if (pipeline.relays.isNotEmpty()) {
        SectionTitle(stringResource(R.string.relay_list))
        for (r in pipeline.relays) {
            Column(Modifier.testTag("relay_row_${r.id}")) {
                Text(r.id + if (r.id == active) " · " + stringResource(R.string.relay_in_use) else "")
                Hint(r.baseUrl)
                if (shared?.contains(r.id) == true) Hint(stringResource(R.string.relay_shared_device))
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            runCatching { talkloft.disconnectRelay(r.id) }
                                .onSuccess {
                                    failed = false
                                    notice = null
                                    message = Message(R.string.relay_disconnected)
                                    changed()
                                }
                                .onFailure { failed = true; message = errorMessage(it) }
                        }
                    },
                    modifier = Modifier.testTag("relay_disconnect_${r.id}"),
                ) { Text(stringResource(R.string.relay_disconnect)) }
            }
        }
        if (active != null) {
            SwitchRow(stringResource(R.string.relay_integrated), pipeline.mode == "integrated", tag = "relay_integrated") { on ->
                scope.launch {
                    runCatching {
                        // 끄면 키를 지운다(기본값 steps) — 기본값과 같은 값을 사용자 값으로 굳히지 않는다(onboarding.md).
                        if (on) talkloft.setSetting("pipeline.mode", SettingValue.Text("integrated")) else talkloft.removeSetting("pipeline.mode")
                    }.onSuccess {
                        version++
                        onChanged()
                    }.onFailure { failed = true; message = errorMessage(it) }
                }
            }
            OutlinedButton(onClick = { scope.launch { runCheck(active) } }, modifier = Modifier.testTag("relay_check")) {
                Text(stringResource(R.string.relay_check))
            }
            // 동기화와 같은 토큰은 연결 링크가 없고, 새 링크로 풀리지도 않는다.
            val rejected = checkMessage?.resId == R.string.net_unauthorized && shared?.contains(active) == true
            MessageLine(if (rejected) Message(R.string.relay_unauthorized_synced) else checkMessage)
            check?.let { UpstreamList(it) }
            runCatching { talkloft.pipelineDisclosure(null, check) }.getOrNull()?.let { PipelineDisclosureCard(it) }
        }
    }

    // 동기화에 연결했고 그 서버의 릴레이를 쓰고 있지 않을 때(D-91). 누를 때만 서버에 묻는다.
    if (inUse == false) {
        SyncRelayCard(
            talkloft,
            relayId = active ?: "home",
            hasRelays = pipeline.relays.isNotEmpty(),
            onConnected = { view ->
                message = null
                notice = Notice(listOf(Message(R.string.sync_relay_connected)) + relayUsedMessages(view), error = false)
                changed()
            },
            onUnfinished = { lines ->
                message = null
                notice = Notice(lines, error = true)
                changed()
            },
        )
    }

    SectionTitle(stringResource(if (pipeline.relays.isEmpty()) R.string.relay_connect else R.string.relay_connect_another))
    if (pipeline.relays.isNotEmpty()) Hint(stringResource(R.string.relay_side_effect_switch))
    RelayConnectForm(
        talkloft,
        env,
        defaultId = if (pipeline.relays.isEmpty()) "home" else "",
        onUnfinished = {
            notice = null
            changed()
        },
    ) { id, view ->
        failed = false
        message = null
        notice = relayUsedMessages(view).takeIf { it.isNotEmpty() }?.let { Notice(it, error = false) }
        integratedChoice = true
        confirming = true
        version++
        check = null
        scope.launch { runCheck(id) }
    }
    MessageLine(message, error = failed)
}

@Composable
fun NoticeLines(notice: Notice?) {
    if (notice != null) MessageLines(notice.lines, notice.error)
}

/** 누른 단추의 결과 문구. 화면 밖일 수 있어 새 문구가 오면 그 자리까지 스크롤한다. */
@Composable
private fun MessageLines(lines: List<Message>, error: Boolean) {
    if (lines.isEmpty()) return
    val requester = remember { BringIntoViewRequester() }
    LaunchedEffect(lines) { requester.bringIntoView() }
    Column(Modifier.bringIntoViewRequester(requester)) {
        lines.forEach { MessageLine(it, error = error) }
    }
}

/**
 * 「동기화 서버의 릴레이 쓰기」(D-91). 누르면 서버에 한 번 물어 전송 표시를 보이고, 「쓰기」를 눌러야 잇는다.
 * [onUnfinished] 는 설정은 바뀌었는데 잇지 못한 때다.
 */
@Composable
private fun SyncRelayCard(
    talkloft: Talkloft,
    relayId: String,
    hasRelays: Boolean,
    onConnected: (RelayUseView) -> Unit,
    onUnfinished: (List<Message>) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var offer by remember { mutableStateOf<SyncRelayOfferView?>(null) }
    var busy by remember { mutableStateOf<Message?>(null) }
    var lines by remember { mutableStateOf<List<Message>>(emptyList()) }
    SectionTitle(stringResource(R.string.sync_relay_title))
    Hint(stringResource(R.string.sync_relay_hint))
    val o = offer
    if (o != null) {
        PipelineDisclosureCard(o.disclosure)
        if (hasRelays) Hint(stringResource(R.string.relay_side_effect_switch))
        Row {
            ActionButton(stringResource(R.string.sync_relay_use), tag = "relay_sync_use", enabled = busy == null) {
                busy = Message(R.string.sync_relay_using)
                lines = emptyList()
                scope.launch {
                    runCatching { talkloft.syncUseRelay(relayId) }
                        .onSuccess {
                            offer = null
                            onConnected(it)
                        }
                        .onFailure {
                            if (it is TalkloftException.RelayUnfinished) {
                                offer = null
                                onUnfinished(relayFailureMessages(it))
                            } else {
                                lines = relayFailureMessages(it)
                            }
                        }
                    busy = null
                }
            }
            TextButton(onClick = { offer = null }, enabled = busy == null) { Text(stringResource(R.string.sync_relay_cancel)) }
        }
    } else {
        OutlinedButton(
            onClick = {
                busy = Message(R.string.sync_relay_asking)
                lines = emptyList()
                scope.launch {
                    runCatching { talkloft.syncRelayOffer() }
                        .onSuccess {
                            offer = it?.takeIf { found -> !found.alreadyUsed }
                            lines = when {
                                it == null -> listOf(Message(R.string.sync_relay_none))
                                it.alreadyUsed -> listOf(Message(R.string.sync_relay_already_used))
                                else -> emptyList()
                            }
                        }
                        .onFailure { lines = listOf(errorMessage(it)) }
                    busy = null
                }
            },
            enabled = busy == null,
            modifier = Modifier.testTag("relay_sync_ask"),
        ) { Text(stringResource(R.string.sync_relay_ask)) }
    }
    MessageLine(busy)
    MessageLines(lines, error = true)
}

/** 연결 링크 칸(QR 또는 붙여넣기, 토큰이 들어 있어 가린 칸)과 릴레이 이름. [onUnfinished] 는 설정이 바뀐 뒤의 실패다. */
@Composable
fun RelayConnectForm(
    talkloft: Talkloft,
    env: AppEnv,
    defaultId: String,
    onUnfinished: () -> Unit,
    onConnected: (String, RelayUseView) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var id by remember { mutableStateOf(defaultId) }
    var uri by remember { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var lines by remember { mutableStateOf<List<Message>>(emptyList()) }
    fun connect(link: String) {
        scope.launch {
            runCatching { talkloft.connectRelay(id.trim(), link) }
                .onSuccess {
                    uri = ""
                    lines = emptyList()
                    onConnected(id.trim(), it)
                }
                .onFailure {
                    lines = relayFailureMessages(it)
                    if (it is TalkloftException.RelayUnfinished) onUnfinished()
                }
        }
    }
    TextRow(stringResource(R.string.relay_id), id, tag = "relay_id", keyboard = KeyboardType.Ascii) { id = it }
    Hint(stringResource(R.string.relay_id_hint))
    if (scanning) {
        QrScanner(env) { text ->
            scanning = false
            connect(text)
        }
    } else {
        OutlinedButton(onClick = { scanning = true }, modifier = Modifier.testTag("relay_scan")) { Text(stringResource(R.string.qr_scan)) }
    }
    SecretField(stringResource(R.string.relay_uri), uri, tag = "relay_uri") { uri = it }
    ActionButton(stringResource(R.string.relay_connect_button), tag = "relay_connect", enabled = uri.isNotBlank() && id.isNotBlank()) {
        connect(uri)
    }
    MessageLines(lines, error = true)
}

@Composable
fun UpstreamList(check: RelayCheckView) {
    for (u in check.upstreams) {
        val role = stringResource(if (u.role == RelayUpstreamRole.STT) R.string.relay_role_stt else R.string.relay_role_llm)
        val status = stringResource(
            when (u.status) {
                RelayUpstreamStatus.UP -> R.string.relay_up
                RelayUpstreamStatus.DOWN -> R.string.relay_down
                RelayUpstreamStatus.UNCHECKED -> R.string.relay_unchecked
            },
        )
        val where = when (val d = u.destination) {
            RelayDestinationView.OwnServer -> u.host
            is RelayDestinationView.Cloud -> "${vendorName(d.vendor)} (${u.host})"
        }
        Hint("$role · $where · $status")
    }
}

@Composable
fun PipelineDisclosureCard(d: PipelineDisclosureView) {
    SectionTitle(stringResource(R.string.disclosure_title))
    Text(stringResource(R.string.disclosure_relay, d.relayHost), modifier = Modifier.testTag("pipeline_disclosure"))
    val sends = buildList {
        if (d.sends.audio) add(stringResource(R.string.sends_audio))
        if (d.sends.dictionary) add(stringResource(R.string.sends_vocabulary))
        if (d.sends.styleAndInstructions) add(stringResource(R.string.sends_style))
        if (d.sends.selectedText) add(stringResource(R.string.sends_selected_text))
    }
    Hint(stringResource(R.string.disclosure_sends, sends.joinToString(", ")))
    if (d.cloudVendors.isNotEmpty()) Hint(stringResource(R.string.disclosure_relay_cloud, d.cloudVendors.joinToString(", ") { vendorName(it) }))
}
