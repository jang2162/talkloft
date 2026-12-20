package dev.talkloft.android.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.LanguageSettingsView
import dev.talkloft.ffi.RetentionView
import dev.talkloft.ffi.SttDestinationView
import dev.talkloft.ffi.SttDisclosureView
import kotlinx.coroutines.launch

/** 쓰기 목록을 차례로 쓴다. 하나가 거절되면 거기서 멈추고 그 오류를 던진다(앞의 쓰기는 이미 커밋됐다). */
suspend fun Talkloft.apply(writes: List<SettingWrite>) {
    for (w in writes) {
        val v = w.value
        if (v == null) removeSetting(w.keyPath) else setSetting(w.keyPath, v)
    }
}

@Composable
fun KeyStateLine(keys: List<ApiKeyView>, name: String?, provider: String?) {
    if (name == null) return
    Hint(stringResource(keyStateText(keys, name, provider)))
}

/** 그 제공자의 키 줄. 같은 키를 쓰는 다른 제공자만 어긋났으면 이 제공자에게는 「저장됨」이다(D-93). */
@StringRes
fun keyStateText(keys: List<ApiKeyView>, name: String, provider: String?): Int {
    val key = keys.firstOrNull { it.name == name }
    return when (key?.state) {
        KeyState.PRESENT -> R.string.key_present
        KeyState.UNREADABLE -> R.string.key_unreadable
        KeyState.OTHER_SERVER ->
            if (provider in key.otherServerProviders) R.string.err_token_other_server else R.string.key_present
        KeyState.TOKEN_UNREADABLE -> R.string.err_token_unreadable
        KeyState.RESERVED -> R.string.err_secret_name_reserved
        KeyState.MISSING, null -> R.string.key_missing
    }
}

@Composable
fun <T> Choice(options: List<T>, selected: T?, label: @Composable (T) -> String, tag: (T) -> String, onSelect: (T) -> Unit) {
    Column {
        for (o in options) {
            Row(
                Modifier
                    .selectable(selected = o == selected, onClick = { onSelect(o) })
                    .testTag(tag(o)),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RadioButton(selected = o == selected, onClick = null)
                Text(label(o))
            }
        }
    }
}

/**
 * 음성 인식(D-75, D-73 칸): 원격 STT 제공자 하나(종류·주소·모델·키·ElevenLabs 무보존·용어 싣기), 연결 확인(누를 때만), 전송 표시
 * (`SttDisclosure`), 받아쓰기 언어(D-76). STT 방식 칸은 없다(Android 는 늘 원격).
 */
@Composable
fun SttScreen(talkloft: Talkloft, env: AppEnv, onBack: () -> Unit) {
    ScreenFrame(stringResource(R.string.screen_stt), onBack) {
        SttProviderEditor(talkloft)
        LanguageEditor(talkloft)
        Hint(stringResource(R.string.help_private_ca))
    }
}

/** 첫 실행 「직접 연결」과 음성 인식 화면이 같이 쓰는 칸. */
@Composable
fun SttProviderEditor(talkloft: Talkloft, onSaved: () -> Unit = {}) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val settings = remember(version) { talkloft.deviceSettings() }
    var keys by remember { mutableStateOf(emptyList<ApiKeyView>()) }
    LaunchedEffect(version) { keys = runCatching { talkloft.apiKeys() }.getOrDefault(emptyList()) }
    var form by remember(version) { mutableStateOf(SttForm.of(settings)) }
    var key by remember { mutableStateOf("") }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    var disclosure by remember(version) { mutableStateOf(runCatching { talkloft.sttDisclosure(null) }.getOrNull()) }
    val current = settings.sttProviders.firstOrNull { it.id == settings.sttRemote }

    SectionTitle(stringResource(R.string.stt_provider))
    Choice(
        SttKind.entries,
        form.kind,
        label = { stringResource(sttKindLabel(it)) },
        tag = { "stt_kind_${it.name}" },
    ) { form = form.copy(kind = it) }
    if (form.kind == SttKind.OWN_SERVER) {
        TextRow(stringResource(R.string.stt_base_url), form.baseUrl, tag = "stt_base_url") { form = form.copy(baseUrl = it) }
        Hint(stringResource(R.string.stt_base_url_hint))
    }
    TextRow(stringResource(R.string.stt_model), form.model, tag = "stt_model", keyboard = KeyboardType.Ascii) {
        form = form.copy(model = it)
    }
    SecretField(stringResource(R.string.stt_key), key, tag = "stt_key") {
        key = it
        form = form.copy(newKey = it.isNotBlank())
    }
    KeyStateLine(keys, current?.keyName?.takeIf { current.kind == form.kind.wire }, current?.id)
    if (form.kind == SttKind.ELEVENLABS) {
        SwitchRow(stringResource(R.string.stt_zero_retention), form.zeroRetention, tag = "stt_zero_retention") {
            form = form.copy(zeroRetention = it)
        }
    }
    SwitchRow(stringResource(R.string.stt_vocabulary), form.vocabulary, tag = "stt_vocabulary") { form = form.copy(vocabulary = it) }
    Row {
        ActionButton(stringResource(R.string.action_save), tag = "stt_save") {
            scope.launch {
                failed = false
                // 「없음」·「읽지 못함」이 아니면 키를 넣으라고 막지 않는다(D-93·D-94).
                val present = keys.any {
                    it.name == current?.keyName && it.state != KeyState.MISSING && it.state != KeyState.UNREADABLE
                }
                val result = sttPlan(settings, form, present).mapCatching { plan ->
                    talkloft.apply(plan.writes)
                    plan.keyName?.let { talkloft.setApiKey(it, key) }
                    plan
                }
                result.onSuccess {
                    key = ""
                    message = Message(R.string.saved)
                    version++
                    onSaved()
                }.onFailure {
                    failed = true
                    message = errorMessage(it)
                }
            }
        }
        ActionButton(stringResource(R.string.stt_check), tag = "stt_check", enabled = current != null) {
            scope.launch {
                failed = false
                message = Message(R.string.checking)
                message = runCatching { talkloft.checkStt(null) }
                    .fold({ c -> failed = c.code != "connected"; sttCheckMessage(c.code, c.status?.toInt()) }, { failed = true; errorMessage(it) })
            }
        }
    }
    MessageLine(message, error = failed)
    disclosure?.let { SttDisclosureCard(it) }
}

@Composable
fun SttDisclosureCard(d: SttDisclosureView) {
    SectionTitle(stringResource(R.string.disclosure_title))
    val where = when (val dest = d.destination) {
        SttDestinationView.ThisDevice -> stringResource(R.string.disclosure_this_device)
        SttDestinationView.OwnServer -> stringResource(R.string.disclosure_own_server, d.host ?: "?")
        is SttDestinationView.Cloud -> stringResource(R.string.disclosure_cloud, vendorName(dest.vendor), d.host ?: "?")
    }
    Text(where, modifier = Modifier.testTag("stt_disclosure"))
    val sends = buildList {
        if (d.audio) add(stringResource(R.string.sends_audio))
        if (d.vocabulary) add(stringResource(R.string.sends_vocabulary))
        if (d.selectionTerms) add(stringResource(R.string.sends_selection_terms))
        if (d.context) add(stringResource(R.string.sends_context))
    }
    Hint(stringResource(R.string.disclosure_sends, sends.joinToString(", ")))
    Hint(
        stringResource(
            when (d.retention) {
                RetentionView.NOT_STORED -> R.string.retention_not_stored
                RetentionView.VENDOR_POLICY -> R.string.retention_vendor
                RetentionView.UNKNOWN -> R.string.retention_unknown
            },
        ),
    )
}

/** 클라우드 회사 이름(화면이 고른다, ffi `SttDestinationView.Cloud`). */
fun vendorName(vendor: String): String = when (vendor) {
    "deepgram" -> "Deepgram"
    "elevenlabs" -> "ElevenLabs"
    "openai" -> "OpenAI"
    "groq" -> "Groq"
    "anthropic" -> "Anthropic"
    else -> vendor
}

fun sttKindLabel(kind: SttKind): Int = when (kind) {
    SttKind.OWN_SERVER -> R.string.stt_kind_own
    SttKind.DEEPGRAM -> R.string.stt_kind_deepgram
    SttKind.ELEVENLABS -> R.string.stt_kind_elevenlabs
}

/** 받아쓰기 언어(D-76): 주 언어 팩과 혼용 언어. 사전 몫이라 동기화된다. */
@Composable
fun LanguageEditor(talkloft: Talkloft) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val lang: LanguageSettingsView? = remember(version) { runCatching { talkloft.languageSettings() }.getOrNull() }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }
    if (lang == null) return
    SectionTitle(stringResource(R.string.lang_title))
    Hint(stringResource(R.string.lang_synced))
    val pack = lang.packs.firstOrNull { it.id == lang.primary }
    val experimental = stringResource(R.string.lang_experimental)
    Choice(lang.packs, pack, label = { if (it.experimental) "${it.native} · $experimental" else it.native }, tag = { "lang_primary_${it.id}" }) { p ->
        if (p.id != lang.primary) {
            scope.launch {
                runCatching { talkloft.setDictationLanguage(p.id, emptyList()) }
                    .onSuccess { failed = false; message = Message(R.string.saved); version++ }
                    .onFailure { failed = true; message = errorMessage(it) }
            }
        }
    }
    if (pack == null) Hint(stringResource(R.string.lang_missing_pack, lang.primary))
    for (code in pack?.mixedOptions.orEmpty()) {
        val on = code in lang.mixed
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(
                checked = on,
                onCheckedChange = { checked ->
                    val next = if (checked) lang.mixed + code else lang.mixed - code
                    scope.launch {
                        runCatching { talkloft.setDictationLanguage(lang.primary, next) }
                            .onSuccess { failed = false; message = Message(R.string.saved); version++ }
                            .onFailure { failed = true; message = errorMessage(it) }
                    }
                },
                modifier = Modifier.testTag("lang_mixed_$code"),
            )
            Text(stringResource(R.string.lang_mixed, lang.packs.firstOrNull { it.id == code }?.native ?: code))
        }
    }
    MessageLine(message, error = failed)
}

/** 정리(LLM, D-75): 체인 하나(내 서버·Anthropic·OpenAI 호환 키) 또는 「LLM 없이」, 키, 시간 제한, 기본 프로필의 말투. */
@Composable
fun LlmScreen(talkloft: Talkloft, onBack: () -> Unit) {
    ScreenFrame(stringResource(R.string.screen_llm), onBack) {
        LlmEditor(talkloft)
        StyleEditor(talkloft)
    }
}

@Composable
fun LlmEditor(talkloft: Talkloft, onSaved: () -> Unit = {}) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val settings = remember(version) { talkloft.deviceSettings() }
    var keys by remember { mutableStateOf(emptyList<ApiKeyView>()) }
    LaunchedEffect(version) { keys = runCatching { talkloft.apiKeys() }.getOrDefault(emptyList()) }
    val initial = LlmChoice.of(settings.llmChain)
    fun fill(choice: LlmChoice?): LlmForm {
        val p = settings.llmProviders.firstOrNull { it.id == choice?.providerId }
        val defaultUrl = if (choice == LlmChoice.OPENAI) "https://api.openai.com/v1" else ""
        return LlmForm(
            choice ?: LlmChoice.NONE, p?.baseUrl ?: defaultUrl, p?.model.orEmpty(), settings.llmTimeoutMs.toString(), newKey = false,
        )
    }
    var form by remember(version) { mutableStateOf(fill(initial)) }
    var key by remember { mutableStateOf("") }
    var message by remember { mutableStateOf<Message?>(null) }
    var failed by remember { mutableStateOf(false) }

    SectionTitle(stringResource(R.string.llm_chain))
    if (initial == null) Hint(stringResource(R.string.llm_other_chain, settings.llmChain.joinToString(" → ")))
    Choice(LlmChoice.entries, form.choice, label = { stringResource(llmLabel(it)) }, tag = { "llm_${it.name}" }) { c ->
        form = fill(c).copy(choice = c)
    }
    if (form.choice != LlmChoice.NONE) {
        if (form.choice.wire == "openai_compatible") {
            TextRow(stringResource(R.string.stt_base_url), form.baseUrl, tag = "llm_base_url") { form = form.copy(baseUrl = it) }
        }
        TextRow(stringResource(R.string.stt_model), form.model, tag = "llm_model", keyboard = KeyboardType.Ascii) { form = form.copy(model = it) }
        SecretField(stringResource(R.string.llm_key), key, tag = "llm_key") {
            key = it
            form = form.copy(newKey = it.isNotBlank())
        }
        KeyStateLine(
            keys,
            settings.llmProviders.firstOrNull { it.id == form.choice.providerId }?.keyName ?: form.choice.keyName,
            form.choice.providerId,
        )
        TextRow(stringResource(R.string.llm_timeout), form.timeoutMs, tag = "llm_timeout", keyboard = KeyboardType.Number) {
            form = form.copy(timeoutMs = it)
        }
    } else {
        Hint(stringResource(R.string.llm_none_hint))
    }
    ActionButton(stringResource(R.string.action_save), tag = "llm_save") {
        scope.launch {
            val result = llmPlan(settings, form).mapCatching { plan ->
                talkloft.apply(plan.writes)
                plan.keyName?.let { talkloft.setApiKey(it, key) }
            }
            result.onSuccess {
                key = ""
                failed = false
                message = Message(R.string.saved)
                version++
                onSaved()
            }.onFailure {
                failed = true
                message = errorMessage(it)
            }
        }
    }
    MessageLine(message, error = failed)
}

fun llmLabel(choice: LlmChoice): Int = when (choice) {
    LlmChoice.NONE -> R.string.llm_none
    LlmChoice.ANTHROPIC -> R.string.llm_anthropic
    LlmChoice.OWN_SERVER -> R.string.llm_own
    LlmChoice.OPENAI -> R.string.llm_openai
}

/** 말투 기본값 = 기본 프로필의 `llm.style`(동기화된다). */
@Composable
fun StyleEditor(talkloft: Talkloft) {
    val scope = rememberCoroutineScope()
    var version by remember { mutableIntStateOf(0) }
    val profile = remember(version) { runCatching { talkloft.profiles() }.getOrDefault(emptyList()).firstOrNull { it.isDefault } }
    var message by remember { mutableStateOf<Message?>(null) }
    if (profile == null) return
    SectionTitle(stringResource(R.string.llm_style))
    Hint(stringResource(R.string.llm_style_hint, profile.name))
    val styles = listOf("minimal", "casual", "polished")
    Choice(styles, profile.style, label = { stringResource(styleLabel(it)) }, tag = { "style_$it" }) { s ->
        if (s != profile.style) {
            scope.launch {
                message = runCatching { talkloft.setProfileKey(profile.id, "llm.style", dev.talkloft.ffi.SettingValue.Text(s)) }
                    .fold({ version++; Message(R.string.saved) }, ::errorMessage)
            }
        }
    }
    MessageLine(message)
}

fun styleLabel(style: String): Int = when (style) {
    "minimal" -> R.string.style_minimal
    "casual" -> R.string.style_casual
    else -> R.string.style_polished
}
