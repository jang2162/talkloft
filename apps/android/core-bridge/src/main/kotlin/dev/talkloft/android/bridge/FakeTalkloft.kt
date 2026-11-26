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
 * 설정 검증을 흉내 내지 않는다 — 규칙은 Rust 쪽 시험이 본다. 여기서는 화면이 기대는 겉면의 꼴(읽기 레코드,
 * 쓰기 결과, 없는 프로필·용어의 거절 코드)만 맞춘다. 거절을 시험하려면 [failNext] 에 던질 예외를 넣는다.
 * API 키 값은 저장하되 어느 읽기에도 싣지 않는다(실제 겉면과 같다).
 */
class FakeTalkloft(
    private val deviceId: String = "01FAKEDEVICE0000000000000",
    initialProfiles: List<ProfileView> = listOf(
        ProfileView(id = "default", name = "default", enabled = true, style = null, isDefault = true),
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

    override suspend fun apiKeys(): List<ApiKeyView> = keys.keys.sorted().map {
        ApiKeyView(name = it, source = KeySource.KEYCHAIN, providers = emptyList(), state = KeyState.PRESENT)
    }

    override suspend fun setApiKey(name: String, value: String) = write("setApiKey") {
        if (name.isEmpty()) throw TalkloftException.Config("empty_key_name", "")
        if (value.isEmpty()) throw TalkloftException.Config("empty_key", "")
        keys[name] = value
    }

    override suspend fun deleteApiKey(name: String): ApiKeyDeleted {
        var deleted = false
        val result = write("deleteApiKey") { deleted = keys.remove(name) != null }
        return ApiKeyDeleted(deleted, result)
    }

    override suspend fun setSetting(keyPath: String, value: SettingValue) = write("setSetting") {
        settings[keyPath] = value
    }

    override suspend fun removeSetting(keyPath: String) = write("removeSetting") { settings.remove(keyPath) }

    override suspend fun addTerm(term: String) = write("addTerm") { if (term !in terms) terms += term }

    override suspend fun removeTerm(term: String) = write("removeTerm") {
        if (!terms.remove(term)) throw TalkloftException.Config("rejected", "dictionary.terms")
    }

    override suspend fun putReplacement(replacement: ReplacementInput) = write("putReplacement") {
        replacements.removeAll { it.pattern == replacement.pattern }
        replacements += ReplacementView(replacement.pattern, replacement.to, replacement.regex, replacement.particles)
    }

    override suspend fun removeReplacement(pattern: String) = write("removeReplacement") {
        if (!replacements.removeAll { it.pattern == pattern }) {
            throw TalkloftException.Config("no_replacement", "")
        }
    }

    override suspend fun addProfile(id: String, name: String?) = write("addProfile") {
        if (profiles.any { it.id == id }) throw TalkloftException.Config("profile_exists", "")
        profiles += ProfileView(id = id, name = name ?: id, enabled = true, style = null, isDefault = false)
    }

    override suspend fun removeProfile(id: String) = write("removeProfile") {
        if (!profiles.removeAll { it.id == id }) throw TalkloftException.Config("no_profile", "")
        profileKeys.remove(id)
    }

    override suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue) = write("setProfileKey") {
        val index = profileIndex(id)
        profileKeys.getOrPut(id) { mutableMapOf() }[keyPath] = value
        when (keyPath) {
            "enabled" -> (value as? SettingValue.Bool)?.let { profiles[index] = profiles[index].copy(enabled = it.value) }
            "name" -> (value as? SettingValue.Text)?.let { profiles[index] = profiles[index].copy(name = it.value) }
            "llm.style" -> (value as? SettingValue.Text)?.let { profiles[index] = profiles[index].copy(style = it.value) }
        }
    }

    override suspend fun removeProfileKey(id: String, keyPath: String) = write("removeProfileKey") {
        profileIndex(id)
        profileKeys[id]?.remove(keyPath)
    }

    override suspend fun setDefaultProfile(id: String?) = write("setDefaultProfile") {
        if (id != null) profileIndex(id)
        for (i in profiles.indices) profiles[i] = profiles[i].copy(isDefault = profiles[i].id == id)
    }

    override fun close() {
        closed = true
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
}
