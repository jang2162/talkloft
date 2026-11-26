package dev.talkloft.android.bridge

import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult
import dev.talkloft.ffi.StartupView
import dev.talkloft.ffi.TalkloftCore

/** 생성 바인딩의 [TalkloftCore] 를 그대로 부르는 실제 파사드. 여는 것은 [TalkloftLoader] 다. */
class RealTalkloft internal constructor(private val core: TalkloftCore) : Talkloft {
    override fun deviceId(): String = core.deviceId()
    override fun startup(): StartupView = core.startup()
    override fun profiles(): List<ProfileView> = core.profiles()
    override fun dictionary(): DictionaryView = core.dictionary()
    override fun deviceSettings(): DeviceSettingsView = core.deviceSettings()

    override suspend fun apiKeys(): List<ApiKeyView> = core.apiKeys()
    override suspend fun setApiKey(name: String, value: String): SettingsWriteResult = core.setApiKey(name, value)
    override suspend fun deleteApiKey(name: String): ApiKeyDeleted = core.deleteApiKey(name)

    override suspend fun setSetting(keyPath: String, value: SettingValue): SettingsWriteResult =
        core.setSetting(keyPath, value)
    override suspend fun removeSetting(keyPath: String): SettingsWriteResult = core.removeSetting(keyPath)

    override suspend fun addTerm(term: String): SettingsWriteResult = core.addTerm(term)
    override suspend fun removeTerm(term: String): SettingsWriteResult = core.removeTerm(term)
    override suspend fun putReplacement(replacement: ReplacementInput): SettingsWriteResult =
        core.putReplacement(replacement)
    override suspend fun removeReplacement(pattern: String): SettingsWriteResult = core.removeReplacement(pattern)

    override suspend fun addProfile(id: String, name: String?): SettingsWriteResult = core.addProfile(id, name)
    override suspend fun removeProfile(id: String): SettingsWriteResult = core.removeProfile(id)
    override suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue): SettingsWriteResult =
        core.setProfileKey(id, keyPath, value)
    override suspend fun removeProfileKey(id: String, keyPath: String): SettingsWriteResult =
        core.removeProfileKey(id, keyPath)
    override suspend fun setDefaultProfile(id: String?): SettingsWriteResult = core.setDefaultProfile(id)

    override fun close() = core.close()
}
