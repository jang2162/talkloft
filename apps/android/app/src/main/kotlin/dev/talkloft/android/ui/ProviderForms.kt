package dev.talkloft.android.ui

import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.SettingEntry
import dev.talkloft.ffi.SettingValue

/** 쓰기 한 칸. [value] 가 `null` 이면 그 칸을 지운다(「기본값으로」). */
data class SettingWrite(val keyPath: String, val value: SettingValue?)

/** 음성 인식 화면의 원격 STT 종류(D-73). Android 는 늘 원격이라 방식 칸이 없다. */
enum class SttKind(val wire: String, val defaultId: String, val keyRequired: Boolean) {
    OWN_SERVER("openai_compatible", "remote", keyRequired = false),
    DEEPGRAM("deepgram", "deepgram", keyRequired = true),
    ELEVENLABS("elevenlabs", "elevenlabs", keyRequired = true),
    ;

    companion object {
        fun of(wire: String?): SttKind? = entries.firstOrNull { it.wire == wire }
    }
}

/** 화면 칸의 값. 빈 글은 「적지 않음」이다. */
data class SttForm(
    val kind: SttKind,
    val baseUrl: String,
    val model: String,
    val vocabulary: Boolean,
    val zeroRetention: Boolean,
    /** 키 칸에 새 값이 있다(값 자체는 여기 두지 않는다 — 키는 `setApiKey` 로만 간다). */
    val newKey: Boolean,
) {
    companion object {
        /** 지금 기기 `stt.remote` 의 제공자로 채운 칸. 없으면 내 서버 빈 칸. */
        fun of(settings: DeviceSettingsView): SttForm {
            val p = settings.sttProviders.firstOrNull { it.id == settings.sttRemote }
            return SttForm(
                kind = SttKind.of(p?.kind) ?: SttKind.OWN_SERVER,
                baseUrl = p?.baseUrl.orEmpty(),
                model = p?.model.orEmpty(),
                vocabulary = p?.vocabulary ?: false,
                zeroRetention = p?.zeroRetention ?: false,
                newKey = false,
            )
        }
    }
}

/** 저장할 것: 쓰기 목록과, 키를 넣을 보안 저장소 이름. */
data class SttPlan(val providerId: String, val writes: List<SettingWrite>, val keyName: String?)

/** 칸을 채우지 않아 저장하지 않는 까닭. */
enum class FormProblem { BASE_URL_REQUIRED, MODEL_REQUIRED, KEY_REQUIRED, TIMEOUT_INVALID }

/**
 * 화면 칸 → 쓰기. 바뀐 칸만 쓴다(D-27: 같은 값을 사용자 값으로 굳히지 않는다). 같은 ID·같은 종류의 제공자가 있으면 칸마다 쓰고
 * (화면에 없는 칸 — `timeout_ms` 등 — 을 지키려고), 없거나 종류가 바뀌면 제공자 맵 하나로 쓴다(맵이어야 처음 쓰기가 검증을
 * 지난다). 그 뒤 기기 `stt.remote` 가 다르면 고른다.
 */
fun sttPlan(settings: DeviceSettingsView, form: SttForm, keyPresent: Boolean): Result<SttPlan> {
    val baseUrl = form.baseUrl.trim()
    val model = form.model.trim()
    if (form.kind == SttKind.OWN_SERVER && baseUrl.isEmpty()) return Result.failure(FormError(FormProblem.BASE_URL_REQUIRED))
    if (form.kind == SttKind.OWN_SERVER && model.isEmpty()) return Result.failure(FormError(FormProblem.MODEL_REQUIRED))
    val current = settings.sttProviders.firstOrNull { it.id == settings.sttRemote }
    val id = if (current != null && current.kind == form.kind.wire) current.id else form.kind.defaultId
    val existing = settings.sttProviders.firstOrNull { it.id == id }
    val keyName = existing?.keyName ?: if (form.newKey || form.kind.keyRequired) "stt-$id" else null
    if (form.kind.keyRequired && !form.newKey && !(keyPresent && existing?.keyName != null)) {
        return Result.failure(FormError(FormProblem.KEY_REQUIRED))
    }
    val prefix = "stt.providers.$id"
    val writes = mutableListOf<SettingWrite>()
    fun text(v: String) = SettingValue.Text(v)
    if (existing != null && existing.kind == form.kind.wire) {
        fun field(name: String, now: String?, next: String) {
            if ((now ?: "") != next) writes += SettingWrite("$prefix.$name", next.takeIf { it.isNotEmpty() }?.let(::text))
        }
        field("base_url", existing.baseUrl, baseUrl)
        field("model", existing.model, model)
        if (existing.vocabulary != form.vocabulary) writes += SettingWrite("$prefix.vocabulary", SettingValue.Bool(form.vocabulary))
        if (form.kind == SttKind.ELEVENLABS && existing.zeroRetention != form.zeroRetention) {
            writes += SettingWrite("$prefix.zero_retention", SettingValue.Bool(form.zeroRetention))
        }
        if (existing.keyName == null && keyName != null) writes += SettingWrite("$prefix.api_key", text("keychain:$keyName"))
    } else {
        val entries = buildList {
            add(SettingEntry("type", text(form.kind.wire)))
            if (baseUrl.isNotEmpty()) add(SettingEntry("base_url", text(baseUrl)))
            if (model.isNotEmpty()) add(SettingEntry("model", text(model)))
            if (keyName != null) add(SettingEntry("api_key", text("keychain:$keyName")))
            if (form.vocabulary) add(SettingEntry("vocabulary", SettingValue.Bool(true)))
            if (form.kind == SttKind.ELEVENLABS && form.zeroRetention) add(SettingEntry("zero_retention", SettingValue.Bool(true)))
        }
        writes += SettingWrite(prefix, SettingValue.Map(entries))
    }
    if (settings.sttRemote != id) writes += SettingWrite("stt.remote", text(id))
    return Result.success(SttPlan(id, writes, keyName.takeIf { form.newKey }))
}

class FormError(val problem: FormProblem) : IllegalArgumentException(problem.name)

/** 정리(LLM) 화면의 고르기(D-75 「정리(LLM)」: 내 서버·Anthropic·OpenAI 호환 키, 또는 「LLM 없이」). */
enum class LlmChoice(val providerId: String?, val wire: String?, val keyName: String?) {
    NONE(null, null, null),
    ANTHROPIC("anthropic-fast", "anthropic", "anthropic"),
    OWN_SERVER("own-llm", "openai_compatible", null),
    OPENAI("openai-fast", "openai_compatible", "openai"),
    ;

    companion object {
        /** 체인 맨 앞으로 고른 것. 화면에 없는 체인(`local` 등)이면 `null`(그대로 둔다). */
        fun of(chain: List<String>): LlmChoice? = when (val head = chain.firstOrNull()) {
            null -> NONE
            else -> entries.firstOrNull { it.providerId == head }
        }
    }
}

data class LlmForm(val choice: LlmChoice, val baseUrl: String, val model: String, val timeoutMs: String, val newKey: Boolean)

data class LlmPlan(val writes: List<SettingWrite>, val keyName: String?)

/**
 * 정리 화면 칸 → 쓰기. 고른 제공자 하나를 체인으로 둔다(끝의 `raw` 는 늘 붙는다). 바뀐 칸만 쓴다. 제공자가 없으면 맵 하나로
 * 만든다. 시간 제한은 기기 `llm.timeout_ms`.
 */
fun llmPlan(settings: DeviceSettingsView, form: LlmForm): Result<LlmPlan> {
    val writes = mutableListOf<SettingWrite>()
    val choice = form.choice
    val id = choice.providerId
    if (id != null) {
        val baseUrl = form.baseUrl.trim()
        val model = form.model.trim()
        if (model.isEmpty()) return Result.failure(FormError(FormProblem.MODEL_REQUIRED))
        if (choice.wire == "openai_compatible" && baseUrl.isEmpty()) return Result.failure(FormError(FormProblem.BASE_URL_REQUIRED))
        val existing = settings.llmProviders.firstOrNull { it.id == id }
        val keyName = existing?.keyName ?: choice.keyName ?: if (form.newKey) id else null
        if (existing != null && existing.kind == choice.wire) {
            if ((existing.baseUrl ?: "") != baseUrl) {
                writes += SettingWrite("llm.providers.$id.base_url", baseUrl.takeIf { it.isNotEmpty() }?.let { SettingValue.Text(it) })
            }
            if (existing.model != model) writes += SettingWrite("llm.providers.$id.model", SettingValue.Text(model))
            if (existing.keyName == null && keyName != null) {
                writes += SettingWrite("llm.providers.$id.api_key", SettingValue.Text("keychain:$keyName"))
            }
        } else {
            writes += SettingWrite(
                "llm.providers.$id",
                SettingValue.Map(
                    buildList {
                        add(SettingEntry("type", SettingValue.Text(choice.wire!!)))
                        if (baseUrl.isNotEmpty()) add(SettingEntry("base_url", SettingValue.Text(baseUrl)))
                        add(SettingEntry("model", SettingValue.Text(model)))
                        if (keyName != null) add(SettingEntry("api_key", SettingValue.Text("keychain:$keyName")))
                    },
                ),
            )
        }
        if (settings.llmChain != listOf(id)) writes += SettingWrite("llm.chain", SettingValue.TextList(listOf(id)))
        val timeout = form.timeoutMs.trim()
        if (timeout.isNotEmpty() && timeout != settings.llmTimeoutMs.toString()) {
            val ms = timeout.toLongOrNull()?.takeIf { it > 0 } ?: return Result.failure(FormError(FormProblem.TIMEOUT_INVALID))
            writes += SettingWrite("llm.timeout_ms", SettingValue.Integer(ms))
        }
        return Result.success(LlmPlan(writes, keyName.takeIf { form.newKey }))
    }
    if (settings.llmChain.isNotEmpty()) writes += SettingWrite("llm.chain", SettingValue.TextList(emptyList()))
    return Result.success(LlmPlan(writes, null))
}

/** Android 패키지 이름 꼴(점으로 나뉜 Java 식별자 둘 이상, D-75 「프로필」). 대소문자를 가린다. */
fun isPackageName(text: String): Boolean = PACKAGE.matches(text)

private val PACKAGE = Regex("^[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+$")
