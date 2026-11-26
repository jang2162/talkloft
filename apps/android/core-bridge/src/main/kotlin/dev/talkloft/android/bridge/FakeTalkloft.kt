package dev.talkloft.android.bridge

import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.KeySource
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.ReplacementView
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult
import dev.talkloft.ffi.StartupView
import dev.talkloft.ffi.TalkloftException

/**
 * 네이티브 라이브러리 없이 도는 가짜 파사드. 화면·IME 시험과 Compose 미리보기가 쓴다.
 *
 * 설정 검증 전체를 흉내 내지 않는다 — 규칙은 Rust 쪽 시험이 본다. 여기서는 화면이 기대는 겉면의 계약만 실제 ffi
 * 와 같게 둔다: 읽기 레코드, 쓰기 결과, ffi 가 쓰기 전에 거절하는 칸(`desktop_only`·`content_field`), 없는 것을
 * 지울 때(용어·치환은 오류 없이 성공, 프로필은 `no_profile`), 없는 기본 프로필(`invalid`/`default`), 키의 앞뒤
 * 공백. 각 규칙 옆에 Rust 의 출처를 적는다. 계약은 `FakeContractTest` 의 시나리오 표가 고정한다.
 * 그 밖의 거절을 시험하려면 [failNext] 에 던질 예외를 넣는다.
 * API 키 값은 저장하되 어느 읽기에도 싣지 않는다(실제 겉면과 같다).
 *
 * 처음 데이터(프로필 `default` 하나, 빈 사전)는 실제와 다르다 — 실제 새 core 는 기본 프로필 셋(`messenger` 가 기본)과
 * 기본 사전으로 시작한다. 시나리오 표는 처음 상태에 기대지 않게 짰다(D-72 작업 E 가 실제에 돌려 맞댐).
 */
class FakeTalkloft(
    private val deviceId: String = "01FAKEDEVICE0000000000000",
    initialProfiles: List<ProfileView> = listOf(
        ProfileView(id = "default", name = "default", enabled = true, style = null, isDefault = true),
    ),
    /**
     * 설정이 참조하는 키 이름 → 그 키를 쓰는 제공자. 기본값은 Android 기본 설정(`config.android.yaml`)의 LLM 제공자다.
     * ffi views.rs `api_keys`: 참조된 키만 상태(있음·없음)와 함께 돌려주고, 참조되지 않은 이름에 넣은 키는 보이지 않는다.
     */
    private val referencedKeys: Map<String, List<String>> = mapOf(
        "anthropic" to listOf("anthropic-fast"),
        "openai" to listOf("openai-fast"),
    ),
) : Talkloft {
    private val profiles = initialProfiles.toMutableList()
    private val terms = mutableListOf<String>()
    private val replacements = mutableListOf<ReplacementView>()
    private val settings = linkedMapOf<String, SettingValue>()
    private val profileKeys = mutableMapOf<String, MutableMap<String, SettingValue>>()
    private val keys = mutableMapOf<String, String>()

    /** 다음 쓰기 한 번이 던질 예외. 던진 뒤 비운다. */
    var failNext: TalkloftException? = null

    /** 지금까지 받은 쓰기 이름(시험이 순서를 본다). 값은 싣지 않는다. */
    val writes = mutableListOf<String>()

    var closed = false
        private set

    fun setting(keyPath: String): SettingValue? = settings[keyPath]
    fun hasApiKey(name: String): Boolean = name in keys

    override fun deviceId(): String = deviceId
    override fun startup(): StartupView = StartupView(settingsCreated = false, warningPaths = emptyList(), keyProblemProviders = emptyList())
    override fun profiles(): List<ProfileView> = profiles.toList()
    override fun dictionary(): DictionaryView = DictionaryView(terms.toList(), replacements.toList())

    override fun deviceSettings(): DeviceSettingsView = DeviceSettingsView(
        sttMode = (settings["stt.mode"] as? SettingValue.Text)?.value ?: "remote_only",
        sttRemote = (settings["stt.remote"] as? SettingValue.Text)?.value,
        sttLanguage = (settings["stt.language"] as? SettingValue.Text)?.value,
        llmChain = (settings["llm.chain"] as? SettingValue.TextList)?.values ?: emptyList(),
        uiLanguage = "system",
    )

    override suspend fun apiKeys(): List<ApiKeyView> = referencedKeys.map { (name, providers) ->
        val state = if (name in keys) KeyState.PRESENT else KeyState.MISSING
        ApiKeyView(name = name, source = KeySource.KEYCHAIN, providers = providers, state = state)
    }

    // host/secrets.rs `set_api_key`·`checked_name`: 이름과 값의 앞뒤 공백을 떼고, 비면 거절한다.
    override suspend fun setApiKey(name: String, value: String) = write("setApiKey") {
        val key = checkedKeyName(name)
        val trimmed = value.trim()
        if (trimmed.isEmpty()) throw TalkloftException.Config("empty_key", "")
        keys[key] = trimmed
    }

    override suspend fun deleteApiKey(name: String): ApiKeyDeleted {
        var deleted = false
        val result = write("deleteApiKey") { deleted = keys.remove(checkedKeyName(name)) != null }
        return ApiKeyDeleted(deleted, result)
    }

    override suspend fun setSetting(keyPath: String, value: SettingValue) = write("setSetting") {
        settings[deviceKey(keyPath)] = value
    }

    override suspend fun removeSetting(keyPath: String) = write("removeSetting") { settings.remove(deviceKey(keyPath)) }

    override suspend fun addTerm(term: String) = write("addTerm") { if (term !in terms) terms += term }

    // config settings/edit.rs `RemoveTerm`: retain — 없는 용어를 지워도 오류가 아니다.
    override suspend fun removeTerm(term: String) = write("removeTerm") { terms.remove(term) }

    // config settings/edit.rs `put_entry`: 같은 pattern 이 있으면 그 자리에서 바꾸고, 없으면 끝에 더한다.
    override suspend fun putReplacement(replacement: ReplacementInput) = write("putReplacement") {
        val view = ReplacementView(replacement.pattern, replacement.to, replacement.regex, replacement.particles)
        val index = replacements.indexOfFirst { it.pattern == replacement.pattern }
        if (index >= 0) replacements[index] = view else replacements += view
    }

    // config settings/edit.rs `RemoveReplacement`: retain — 없는 패턴을 지워도 오류가 아니다.
    override suspend fun removeReplacement(pattern: String) = write("removeReplacement") {
        replacements.removeAll { it.pattern == pattern }
    }

    override suspend fun addProfile(id: String, name: String?) = write("addProfile") {
        if (profiles.any { it.id == id }) throw TalkloftException.Config("profile_exists", "")
        profiles += ProfileView(id = id, name = name ?: id, enabled = true, style = null, isDefault = false)
    }

    // config settings/edit.rs `RemoveProfile`: 지운 프로필이 기본이었으면 기본도 지운다.
    override suspend fun removeProfile(id: String) = write("removeProfile") {
        profiles.removeAt(profileIndex(id))
        profileKeys.remove(id)
    }

    override suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue) = write("setProfileKey") {
        profileBodyKey(keyPath)
        val index = profileIndex(id)
        profileKeys.getOrPut(id) { mutableMapOf() }[keyPath] = value
        when (keyPath) {
            "enabled" -> (value as? SettingValue.Bool)?.let { profiles[index] = profiles[index].copy(enabled = it.value) }
            "name" -> (value as? SettingValue.Text)?.let { profiles[index] = profiles[index].copy(name = it.value) }
            "llm.style" -> (value as? SettingValue.Text)?.let { profiles[index] = profiles[index].copy(style = it.value) }
        }
    }

    override suspend fun removeProfileKey(id: String, keyPath: String) = write("removeProfileKey") {
        profileBodyKey(keyPath)
        profileIndex(id)
        profileKeys[id]?.remove(keyPath)
    }

    // config validate.rs: `default` 가 없는 프로필을 가리키면 전체 검증 오류 → ffi error.rs `invalid`, 첫 오류 칸 `default`.
    override suspend fun setDefaultProfile(id: String?) = write("setDefaultProfile") {
        if (id != null && profiles.none { it.id == id }) throw TalkloftException.Config("invalid", "default")
        for (i in profiles.indices) profiles[i] = profiles[i].copy(isDefault = profiles[i].id == id)
    }

    override fun close() {
        closed = true
    }

    private fun checkedKeyName(name: String): String =
        name.trim().ifEmpty { throw TalkloftException.Config("empty_key_name", "") }

    // ffi core.rs `device_key`: 이 칸이거나 그 아래·조상을 쓰면 아무것도 쓰지 않고 거절한다.
    private fun deviceKey(keyPath: String): String {
        if (touches(keyPath, DESKTOP_ONLY_DEVICE_KEYS)) throw TalkloftException.Config("desktop_only", keyPath)
        return keyPath
    }

    // ffi core.rs `profile_key`: 전용 단축키·출력 방식은 desktop_only, 지시문은 content_field.
    private fun profileBodyKey(keyPath: String) {
        if (touches(keyPath, DESKTOP_ONLY_PROFILE_KEYS)) throw TalkloftException.Config("desktop_only", keyPath)
        if (touches(keyPath, CONTENT_PROFILE_KEYS)) throw TalkloftException.Config("content_field", keyPath)
    }

    private fun profileIndex(id: String): Int =
        profiles.indexOfFirst { it.id == id }.takeIf { it >= 0 } ?: throw TalkloftException.Config("no_profile", "")

    private inline fun write(name: String, block: () -> Unit): SettingsWriteResult {
        check(!closed) { "closed" }
        failNext?.let {
            failNext = null
            throw it
        }
        block()
        writes += name
        return SettingsWriteResult(applied = true, assemblyCode = null, warningPaths = emptyList(), keyProblemProviders = emptyList())
    }

    private companion object {
        // ffi core.rs 의 같은 이름 상수와 같게 둔다.
        val DESKTOP_ONLY_DEVICE_KEYS = listOf(
            "hotkeys", "logging.content_debug_until", "history.keep_recent_audio", "history.keep_audio",
        )
        val DESKTOP_ONLY_PROFILE_KEYS = listOf("hotkey", "output")
        val CONTENT_PROFILE_KEYS = listOf("llm.instructions")

        /** ffi core.rs `touches`: 그 칸이거나 그 아래, 또는 그 조상. 빈 경로는 보지 않는다. */
        fun touches(path: String, keys: List<String>): Boolean {
            if (path.isEmpty()) return false
            val segs = path.split('.')
            return keys.any { key ->
                val k = key.split('.')
                segs.take(k.size) == k || k.take(segs.size) == segs
            }
        }
    }
}
