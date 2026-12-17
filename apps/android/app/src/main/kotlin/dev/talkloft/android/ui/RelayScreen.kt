package dev.talkloft.android.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.OutlinedButton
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
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.RelayCheckView
import dev.talkloft.ffi.RelayDestinationView
import dev.talkloft.ffi.RelayUpstreamRole
import dev.talkloft.ffi.RelayUpstreamStatus
import dev.talkloft.ffi.SettingValue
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
    val active = pipeline.relay?.takeIf { id -> pipeline.relays.any { it.id == id } }

    suspend fun runCheck(id: String) {
        checkMessage = Message(R.string.checking)
        runCatching { talkloft.checkRelay(id) }
            .onSuccess { check = it; checkMessage = Message(if (it.readsBundle) R.string.relay_check_ok else R.string.relay_check_old) }
            .onFailure { check = null; checkMessage = errorMessage(it) }
    }
    // 화면을 연 때 한 번(규칙 11).
    LaunchedEffect(active) { if (active != null && !confirming) runCheck(active) }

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
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            runCatching { talkloft.disconnectRelay(r.id) }
                                .onSuccess {
                                    failed = false
                                    message = Message(R.string.relay_disconnected)
                                    check = null
                                    version++
                                    onChanged()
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
            MessageLine(checkMessage)
            check?.let { UpstreamList(it) }
            runCatching { talkloft.pipelineDisclosure(null, check) }.getOrNull()?.let { PipelineDisclosureCard(it) }
        }
    }

    SectionTitle(stringResource(if (pipeline.relays.isEmpty()) R.string.relay_connect else R.string.relay_connect_another))
    if (pipeline.relays.isNotEmpty()) Hint(stringResource(R.string.relay_side_effect_switch))
    RelayConnectForm(talkloft, env, defaultId = if (pipeline.relays.isEmpty()) "home" else "") { id ->
        failed = false
        message = null
        integratedChoice = true
        confirming = true
        version++
        check = null
        scope.launch { runCheck(id) }
    }
    MessageLine(message, error = failed)
}

/** 연결 링크 칸(QR 또는 붙여넣기, 토큰이 들어 있어 가린 칸)과 릴레이 이름. */
@Composable
fun RelayConnectForm(talkloft: Talkloft, env: AppEnv, defaultId: String, onConnected: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    var id by remember { mutableStateOf(defaultId) }
    var uri by remember { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<Message?>(null) }
    fun connect(link: String) {
        scope.launch {
            runCatching { talkloft.connectRelay(id.trim(), link) }
                .onSuccess {
                    uri = ""
                    message = null
                    onConnected(id.trim())
                }
                .onFailure { message = errorMessage(it) }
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
    MessageLine(message, error = true)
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
