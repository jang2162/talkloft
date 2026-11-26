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

/**
 * 화면·IME 코드가 talkloft core 를 부르는 유일한 길(D-75 「앱 구성」).
 *
 * 화면 시험이 libtalkloft_ffi.so 없이 [FakeTalkloft] 로 돌게 하려고 생성 바인딩의 객체(`TalkloftCore`)를
 * 직접 부르지 않고 이 인터페이스만 부른다. 레코드(`ProfileView` 등)와 오류(`TalkloftException`)는 생성 바인딩의
 * 타입을 그대로 쓴다 — 평범한 Kotlin 클래스라 만들 때 네이티브 라이브러리를 읽지 않는다.
 *
 * 메서드는 ffi 겉면(docs/guides/design/ffi.md 「겉면」)과 일대일이다. ffi 가 겉면을 더하면(세션·동기화) 여기에도
 * 더하고 [RealTalkloft]·[FakeTalkloft] 를 함께 고친다. 실패는 `TalkloftException` 이고 문구는 `code` 로 고른다.
 */
interface Talkloft : AutoCloseable {
    fun deviceId(): String
    fun startup(): StartupView
    fun profiles(): List<ProfileView>
    fun dictionary(): DictionaryView
    fun deviceSettings(): DeviceSettingsView

    suspend fun apiKeys(): List<ApiKeyView>
    suspend fun setApiKey(name: String, value: String): SettingsWriteResult
    suspend fun deleteApiKey(name: String): ApiKeyDeleted

    suspend fun setSetting(keyPath: String, value: SettingValue): SettingsWriteResult
    suspend fun removeSetting(keyPath: String): SettingsWriteResult

    suspend fun addTerm(term: String): SettingsWriteResult
    suspend fun removeTerm(term: String): SettingsWriteResult
    suspend fun putReplacement(replacement: ReplacementInput): SettingsWriteResult
    suspend fun removeReplacement(pattern: String): SettingsWriteResult

    suspend fun addProfile(id: String, name: String?): SettingsWriteResult
    suspend fun removeProfile(id: String): SettingsWriteResult
    suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue): SettingsWriteResult
    suspend fun removeProfileKey(id: String, keyPath: String): SettingsWriteResult
    suspend fun setDefaultProfile(id: String?): SettingsWriteResult
}
