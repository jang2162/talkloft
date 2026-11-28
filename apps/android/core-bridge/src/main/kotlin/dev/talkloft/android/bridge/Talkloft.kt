package dev.talkloft.android.bridge

import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.ProfileChoiceView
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

    // --- 받아쓰기 세션(D-72 작업 C, D-75 작업 B) ---

    /** Silero VAD 모델 파일 경로(APK 자산을 앱 폴더에 푼 것). `null` 이면 지운다. */
    fun setVadModel(path: String?)

    /** 이 입력 칸에서 쓸 프로필: 칩(`profileId`) → `match.android_package` → `default`. 없으면 `null`. */
    fun chooseProfile(appPackage: String?, profileId: String?): ProfileChoiceView?

    /**
     * 받아쓰기를 시작한다. 막히면 `TalkloftException.NotReady(reason)`: `no_stt`·`no_local_stt`·`vad_failed`·`busy`.
     */
    suspend fun startDictation(request: DictationRequest, listener: DictationListener): Dictation

    /** `commitText` 의 결과를 기록에 알린다(D-78). 바꾼 행이 있었으면 `true`. */
    suspend fun reportInsert(utteranceId: String, result: InsertResult): Boolean

    /**
     * 미리보기 띠를 닫은 결과를 기록에 알린다(ffi `report_preview`): `INSERTED` → `inserted`, `FAILED` → `insert_failed`
     * (D-78), `DISCARDED` → `cancelled`(결과 글은 남는다). `previewMs` 는 띠를 연 뒤 닫기까지, 되돌린 조각이 있으면 수정
     * 로그가 남는다. 바꾼 행이 있었으면 `true`. `FAILED` 뒤 「넣기」는 [reportInsert] 다.
     */
    suspend fun reportPreview(utteranceId: String, draft: PreviewDraft, result: PreviewResult, previewMs: Long): Boolean

    /** 세션 밖에서 띠 하나를 만든다(ffi `PreviewDraft.new`: `output` 을 조각으로 나눠 `input` 에 맞춤). 계약 표가 쓴다. */
    fun previewDraft(output: DictatedText, input: DictatedText): PreviewDraft

    /** 커서 앞 글자(읽지 못했으면 `null`)와 넣을 글로 앞에 공백 하나를 붙일지(host 규칙, D-75 「입력」). */
    fun needsLeadingSpace(beforeCursor: String?, text: DictatedText): Boolean
}
