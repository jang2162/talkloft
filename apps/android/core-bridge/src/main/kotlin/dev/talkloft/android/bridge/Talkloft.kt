package dev.talkloft.android.bridge

import dev.talkloft.ffi.SyncRelayOfferView
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.RelayUseView
import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.RelayCheckView
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.ProfileChoiceView
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult
import dev.talkloft.ffi.StartupView
import dev.talkloft.ffi.LanguageSettingsView
import dev.talkloft.ffi.SttCheckView
import dev.talkloft.ffi.SttDisclosureView
import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.FirstSyncView
import dev.talkloft.ffi.SyncDevicesView
import dev.talkloft.ffi.SyncRotateView
import dev.talkloft.ffi.SyncSharedRelays
import dev.talkloft.ffi.SyncRunView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncStatusView
import dev.talkloft.ffi.SyncTrigger
import dev.talkloft.ffi.SyncUnlockView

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
     * 통합 처리(`pipeline.mode: integrated`)의 릴레이가 있으면 원격 STT 가 없어도 시작한다(D-74 작업 F).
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

    // --- 릴레이(D-74 작업 F, ffi relay.rs) ---

    /** 기기 설정 `pipeline`: 처리 방식(`steps`·`integrated`), 쓸 릴레이, 연결한 릴레이 목록. 토큰은 없다. */
    fun pipelineSettings(): PipelineSettingsView

    /**
     * QR 로 읽은 연결 URI(`talkloft-relay:<판>:<토큰>:<주소>`)로 연결한다. 토큰은 `SecretStore` 의 `relay-<relayId>` 에만,
     * 설정에는 `keychain:relay-<relayId>` 참조와 `pipeline.relay` 를 쓴다. `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로
     * 받아쓰기」를 사람이 확인하면 `setSetting("pipeline.mode", Text("integrated"))`. 거절은 `Config`: `relay_uri_*`,
     * `relay_id`, `invalid`(`pipeline.relays.<id>.base_url`, `http` 인데 루프백·사설망이 아님). [uri] 를 로그에 넣지 않는다 —
     * 토큰이 든 비밀이라 동기화 연결 코드처럼 `CharSequence` 로 받아 ffi 에는 `SensitiveText` 로 넘긴다.
     */
    suspend fun connectRelay(relayId: String, uri: CharSequence): RelayUseView

    /** 연결을 끊는다: 쓰이고 있으면 `pipeline.mode` 를 `steps` 로, 설정의 릴레이와 토큰을 지운다. */
    suspend fun disconnectRelay(relayId: String): ApiKeyDeleted

    /**
     * 연결 확인(누를 때만): `/v1/info` 한 번. 실패는 `Config(unknown_relay)`, `Auth(keychain:relay-<id>)`,
     * `Network(kind)`(`connect`·`timeout`·`unauthorized`·`status`·`protocol`·`malformed`·`invalid_address`).
     */
    suspend fun checkRelay(relayId: String): RelayCheckView

    /** 통합 처리 전송 표시. 통합 처리가 아니면 `null`. [check] 를 주면 업스트림·클라우드 회사를 채운다. */
    fun pipelineDisclosure(profileId: String?, check: RelayCheckView?): PipelineDisclosureView?

    // --- 설정 화면(D-75 작업 D, ffi screens.rs) ---

    /** STT 전송 표시(D-73): 그 프로필(없으면 기기 설정)로 받아쓰면 오디오가 어디로 가는가. 원격이 없으면 `null`. */
    fun sttDisclosure(profileId: String?): SttDisclosureView?

    /**
     * 원격 STT 연결 확인(누를 때만): [remote](없으면 기기 `stt.remote`)의 키만 읽어 무음 요청 하나. 결과 `code` 는
     * `connected`·`auth_failed`·`not_found`·`server_error`·`connect_failed`·`timed_out`·`malformed_response`·
     * `missing_key`·`invalid_address`·`token_other_server`·`token_unreadable`·`secret_name_reserved`·`not_configured`.
     */
    suspend fun checkStt(remote: String?): SttCheckView

    /** 받아쓰기 언어(사전 몫, 동기화된다)와 고를 수 있는 팩. */
    fun languageSettings(): LanguageSettingsView

    /** 주 언어·혼용 언어를 정한다. 없는 팩은 `Config(invalid, language.primary)` 이고 아무것도 쓰지 않는다. */
    suspend fun setDictationLanguage(primary: String, mixed: List<String>): SettingsWriteResult

    /** 최근 받아쓰기(새것부터, 많아야 500줄). */
    suspend fun history(limit: Int): List<HistoryEntry>

    /** 한 발화. 없거나 지웠으면 `null`, ULID 가 아니면 `Internal(utterance_id)`. */
    suspend fun historyDetail(utteranceId: String): HistoryDetail?

    /** 기록에서 지운다. 지웠으면 `true`. */
    suspend fun deleteHistory(utteranceId: String): Boolean

    /**
     * 고친 결과를 수정 로그에 더한다(`history_edit`). 보이는 결과와 같으면 `false`. 빈 글은 `Config(empty_text)`, 없는 발화는
     * `Config(no_utterance)`. [text] 를 로그에 넣지 않는다 — 실제 파사드가 받자마자 `SensitiveText` 로 감싼다.
     */
    suspend fun saveCorrection(utteranceId: String, text: CharSequence): Boolean

    /** 진단 정보의 설정 사본(데스크톱과 같은 가림, 몫마다 한 파일). */
    suspend fun diagnosticsSettings(): List<DiagnosticsFile>

    // --- 동기화(D-75 작업 E, ffi sync.rs) ---
    // 동기화 키가 든 글자(연결 코드·초대 링크·복구 초대)와 복구 암호문구는 `CharSequence` 로 받아 실제 파사드가 받자마자
    // `SensitiveText` 로 감싼다. 로그·저장 상태에 넣지 않는다. 실패는 `TalkloftException.Sync(code)`(host `SyncProblem::kind`).

    /** 지금 상태. 설정 DB 와 이 프로세스의 기억만 읽고 서버에 묻지 않는다. 연결 전에는 몫 목록이 비어 있다. */
    fun syncStatus(): SyncStatusView

    /**
     * 연결 흐름 ①: 초대 링크(`<서버>/invite/<코드>`) 또는 연결 코드(`talkloft-sync:…`, QR 과 같은 글자). 첫 동기화는 하지
     * 않는다 — 몫을 고른 뒤 [syncFirst]. 그때까지 [syncOn] 은 서버에 묻지 않는다(`firstPending`).
     */
    suspend fun syncConnect(input: CharSequence): SyncStatusView

    /** 복구 초대(`<서버>/recover/<코드>`)와 복구 암호문구로 붙는다(D-79). 암호문구가 틀리면 `wrong_passphrase` 이고 연결된 채 키가 없다. */
    suspend fun syncConnectRecovery(link: CharSequence, passphrase: CharSequence): SyncStatusView

    /** 연결 흐름을 마치지 않고 떠났다. 기다리던 중이었으면 `true`(부르는 쪽이 곧 한 번 [syncOn] 한다 — 기본은 합치기). */
    fun syncLeaveFlow(): Boolean

    /** 연결 흐름 ④ 앞: 두 방식이 바꿀 수(서버 행을 받기만 한다). */
    suspend fun syncPreviewFirst(): FirstSyncView

    /** 연결 흐름 ④: 첫 동기화(합치기·서버 값으로 바꾸기). */
    suspend fun syncFirst(mode: FirstSyncMode): SyncRunView

    /** 「지금 동기화」. */
    suspend fun syncNow(): SyncRunView

    /**
     * 부르는 때(IME·설정 화면·변경 5초 뒤·WorkManager)의 동기화. 서버에 묻지 않았으면 `null`: 연결 안 함, 첫 동기화 고르기
     * 기다림, 다른 동기화가 도는 중, 변경 뒤인데 올릴 것이 없음, IME·설정 화면인데 마지막으로 물은 지 1분이 안 됨. 간격 없이 한 번 돌릴 때는 `PERIODIC`.
     */
    suspend fun syncOn(trigger: SyncTrigger): SyncRunView?

    /** 몫 하나를 켜고 끈다(설정 DB 만). 기록 몫은 처음에 꺼져 있다. */
    suspend fun syncSetScope(scope: SyncScope, enabled: Boolean): SyncStatusView

    /** 연결 흐름 ③·「복구 암호문구 바꾸기」. 12자보다 짧으면 `recovery`. */
    suspend fun syncSetRecovery(passphrase: CharSequence)

    /** 「새 기기 연결」: 연결 코드(10분, 한 번). */
    suspend fun syncLinkCode(): SyncLinkCode

    /** 기기 목록(누를 때만, 서버에 묻는다). */
    suspend fun syncDevices(): SyncDevicesView

    suspend fun syncRevoke(deviceId: String)

    /** 「동기화 키 바꾸기」(D-79). [passphrase] 가 없으면 서버의 옛 복구본이 지워진다. */
    suspend fun syncRotateKey(passphrase: CharSequence?): SyncRotateView

    /** 「동기화 키 되찾기」(D-79). `fresh` 면 첫 동기화 고르기를 기다린다. */
    suspend fun syncRecoverKey(passphrase: CharSequence): SyncUnlockView

    /** 「연결 끊기」. 서버에서 해제됐으면 `true`. 끊은 뒤 부르는 쪽이 주기 작업을 지운다. */
    suspend fun syncDisconnect(force: Boolean = false): SyncDisconnectView

    /**
     * 동기화 서버에 릴레이가 있는지 기기 토큰으로 한 번 묻는다(D-91). 없으면 `null`. 연결 흐름과 사람이 누른 때에만 부른다
     * (규칙 11).
     */
    suspend fun syncRelayOffer(): SyncRelayOfferView?

    /**
     * 동기화 서버의 릴레이를 `relayId`(쓰는 릴레이, 없으면 `home`)로 쓴다. `pipeline.mode` 는 바꾸지 않는다. 거절은
     * [connectRelay] 와 같고, 설정을 바꾼 뒤의 실패는 `TalkloftException.RelayUnfinished` 다. 동기화 연결은 남는다.
     */
    suspend fun syncUseRelay(relayId: String): RelayUseView

    /** 이 기기의 동기화 토큰을 쓰는 릴레이와, 동기화를 끊으면 키를 잃는 제공자. */
    suspend fun syncSharedRelays(): SyncSharedRelays

    /** 동기화 서버의 릴레이를 지금 쓰는 중인가. 네트워크를 쓰지 않는다. */
    suspend fun syncRelayInUse(): Boolean
}
