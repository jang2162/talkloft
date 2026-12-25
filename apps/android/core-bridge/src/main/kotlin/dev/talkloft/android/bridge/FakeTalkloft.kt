package dev.talkloft.android.bridge

import dev.talkloft.ffi.SyncRelayOfferView
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.SyncRelayBlock
import dev.talkloft.ffi.RelayUseView
import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictationStatus
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.InsertMode
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.PipelineSendsView
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.RelayCheckView
import dev.talkloft.ffi.RelayDestinationView
import dev.talkloft.ffi.RelayView
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.ProfileChoiceSource
import dev.talkloft.ffi.ProfileChoiceView
import dev.talkloft.ffi.SessionState
import dev.talkloft.ffi.KeySource
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.ReplacementView
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult
import dev.talkloft.ffi.StartupView
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.ffi.LanguagePackView
import dev.talkloft.ffi.LanguageSettingsView
import dev.talkloft.ffi.LlmProviderView
import dev.talkloft.ffi.RetentionView
import dev.talkloft.ffi.SttCheckView
import dev.talkloft.ffi.SttDestinationView
import dev.talkloft.ffi.SttDisclosureView
import dev.talkloft.ffi.SttProviderView
import kotlinx.coroutines.CompletableDeferred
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
 * 네이티브 라이브러리 없이 도는 가짜 파사드. 화면·IME 시험과 Compose 미리보기가 쓴다.
 *
 * 설정 검증 전체를 흉내 내지 않는다 — 규칙은 Rust 쪽 시험이 본다. 여기서는 화면이 기대는 겉면의 계약만 실제 ffi
 * 와 같게 둔다: 읽기 레코드, 쓰기 결과, ffi 가 쓰기 전에 거절하는 칸(`desktop_only`·`content_field`), 없는 것을
 * 지울 때(용어·치환은 오류 없이 성공, 프로필은 `no_profile`), 없는 기본 프로필(`invalid`/`default`), 키의 앞뒤
 * 공백. 각 규칙 옆에 Rust 의 출처를 적는다. 계약은 `FakeContractTest` 의 시나리오 표가 고정한다.
 * 그 밖의 거절을 시험하려면 [failNext] 에 던질 예외를 넣는다.
 * API 키 값은 저장하되 어느 읽기에도 싣지 않는다(실제 겉면과 같다).
 *
 * 받아쓰기 세션(D-75 작업 B)은 대본대로 돈다: [sttReady] 가 거짓이면 실제 새 core 처럼 `no_stt` 로 막고, 참이면 [nextResult]
 * 를 돌려준다. [processing] 을 두면 `finish` 가 그것이 끝나기를 기다린다(처리 중에 키보드가 내려가는 시험). 한 번에
 * 받아쓰기 하나(`busy`), `reportInsert` 의 상태 바꾸기(D-78), 프로필 고르기(칩 → `match.android_package` → `default`),
 * 띄어쓰기 판정(host `needs_leading_space` 의 사본)은 실제와 같게 둔다.
 *
 * 릴레이(D-74 작업 F)는 연결 URI 읽기·ID 꼴·주소 규칙(ffi relay.rs, config pipeline.rs `relay_url_problem` 의 사본), 토큰을
 * 키 저장소에만 두기, 끊기, 전송 표시의 고르기(프로필 `pipeline.mode` → 기기 값, 릴레이 있음)를 실제와 같게 둔다. 연결 확인은
 * 네트워크가 없으므로 [relayCheck] 대본을 돌려준다(없으면 `Network(connect)`). 통합 처리 릴레이가 있으면 [sttReady] 가
 * 거짓이어도 받아쓰기를 시작한다.
 *
 * 동기화(D-75 작업 E)는 [sync]([FakeSync])의 대본 서버다. 사전·프로필·받아쓰기 언어 쓰기와 기록 고치기·지우기가 그 몫의 올릴
 * 것을 늘린다(연결했고 몫이 켜져 있을 때).
 *
 * 처음 데이터(프로필 `default` 하나, 빈 사전)는 실제와 다르다 — 실제 새 core 는 기본 프로필 셋(`messenger` 가 기본)과
 * 기본 사전으로 시작한다. 시나리오 표는 처음 상태에 기대지 않게 짰다(D-72 작업 E 가 실제에 돌려 맞댐).
 */
class FakeTalkloft(
    private val deviceId: String = "01FAKEDEVICE0000000000000",
    initialProfiles: List<ProfileView> = listOf(
        fakeProfile("default", isDefault = true),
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
    /** `pipeline.relays`: ID → 주소(ID 순서, 실제의 BTreeMap 과 같다). */
    private val relays = sortedMapOf<String, String>()
    /** `pipeline.relay`. */
    private var relay: String? = null

    /** 다음 `checkRelay` 들이 돌려줄 결과(릴레이 `/v1/info` 의 대본). `null` 이면 `Network(connect)`. */
    var relayCheck: RelayCheckView? = null

    /** 동기화의 대본 서버(D-75 작업 E). */
    val sync = FakeSync { deviceId }

    /** 다음 릴레이 연결(링크·동기화 서버) 한 번의 실패(대본). `RelayUnfinished` 는 설정을 쓴 뒤의 실패라 토큰만 없다. */
    var relayLinkFailure: TalkloftException? = null

    /** 릴레이 연결이 지웠다고 알릴 제공자 키 경로(대본). */
    var relayKeysRemoved: List<String> = emptyList()

    /** 동기화 끊기에서 함께 끊는 릴레이를 끊지 못하는 까닭(대본). */
    var relayReleaseFailure: SyncRelayBlock? = null

    /** 릴레이 토큰을 키로 쓰는 제공자(대본). 끊기 앞의 알림과 끊기 결과에 싣는다. */
    var relayGatewayUsers: List<String> = emptyList()

    /** 릴레이 토큰이나 기록을 읽지 못한다(대본). 그 릴레이를 다시 연결하면 풀린다. */
    var relayTokenUnsendable = false

    /** 다음 릴레이 연결 확인의 실패(대본). */
    var relayCheckFailure: TalkloftException? = null

    /** 다음 제안 묻기의 실패(대본). */
    var relayOfferFailure: TalkloftException? = null

    /** 있으면 함께 끊기는 릴레이의 목록이 이것이 끝날 때까지 오지 않는다(대본). */
    var sharedRelaysGate: CompletableDeferred<Unit>? = null

    /** 릴레이를 끊은 뒤 동기화 끊기가 실패하는 동기화 오류 코드(대본). */
    var syncDisconnectFailure: String? = null

    /** 그 실패 전에 연결은 이미 지워졌다(host 는 설정의 연결을 먼저 지우고 비밀을 지운다). */
    var syncDisconnectDropsFirst = false

    /** 끊기·릴레이 쓰기가 이것이 끝나기를 기다린다(대본) — 도는 중에 화면이 사라지는 때를 만든다. */
    var syncWorkGate: CompletableDeferred<Unit>? = null

    /** 다음 쓰기 한 번이 던질 예외. 던진 뒤 비운다. */
    var failNext: TalkloftException? = null

    /** 지금까지 받은 쓰기 이름(시험이 순서를 본다). 값은 싣지 않는다. */
    val writes = mutableListOf<String>()

    var closed = false
        private set

    /** 거짓이면 `startDictation` 이 `NotReady(no_stt)` 다(원격·클라우드 STT 가 설정되지 않은 새 core). */
    var sttReady = false

    /** 다음 `startDictation` 이 던질 예외(`NotReady(vad_failed)` 등). 던진 뒤 비운다. */
    var startFailure: TalkloftException? = null

    /** 다음 `finish` 가 돌려줄 결과. `null` 이면 「받아쓴 것이 없음」(`EMPTY`). */
    var nextResult: FakeResult? = null

    /** 두면 `finish` 가 이것이 끝나기를 기다린다. */
    var processing: CompletableDeferred<Unit>? = null

    /** 마지막으로 시작한 받아쓰기(시험이 넣은 PCM·취소를 본다). */
    var lastDictation: FakeDictation? = null
        private set

    var vadModel: String? = null
        private set

    /** 마지막으로 결과에 실은 띠(시험이 닫혔는지 본다). */
    var lastPreview: FakePreviewDraft? = null
        private set

    private var dictating = false
    private var nextUtterance = 0L
    private val utterances = mutableMapOf<String, String>()

    private val previews = mutableMapOf<String, FakePreviewRecord>()

    /** 기록 상태(storage.md `utterance.status`): `insert_unconfirmed`·`inserted`·`insert_failed`·`empty`·`cancelled`. */
    fun utteranceStatus(id: String): String? = utterances[id]

    /** `reportPreview` 가 기록에 쓴 것(미리보기 열과 수정 로그). */
    fun previewRecord(id: String): FakePreviewRecord? = previews[id]

    fun setting(keyPath: String): SettingValue? = settings[keyPath]

    /** 시험용: 프로필 본문에 저장된 칸(없으면 `null` — 기본값을 따름). */
    fun profileSetting(id: String, keyPath: String): SettingValue? = profileKeys[id]?.get(keyPath)
    fun hasApiKey(name: String): Boolean = name in keys

    override fun deviceId(): String = deviceId
    override fun startup(): StartupView = StartupView(settingsCreated = false, warningPaths = emptyList(), keyProblemProviders = emptyList())
    // ffi views.rs `profiles`: 대상 앱, 창 제목, 이 기기 STT 방식(프로필 → 기기), 처리 방식(프로필 → 기기)과 릴레이 있음.
    override fun profiles(): List<ProfileView> = profiles.map { p ->
        val keys = profileKeys[p.id].orEmpty()
        val sttMode = (keys["stt.mode"] as? SettingValue.Text)?.value ?: deviceText("stt.mode") ?: "remote_only"
        val mode = (keys["pipeline.mode"] as? SettingValue.Text)?.value ?: pipelineMode()
        val integrated = mode == "integrated"
        p.copy(
            androidPackages = (keys["match.android_package"] as? SettingValue.TextList)?.values.orEmpty(),
            hasWindowTitle = (keys["match.window_title"] as? SettingValue.TextList)?.values.orEmpty().isNotEmpty(),
            localStt = sttMode == "local",
            integrated = integrated,
            integratedWithoutRelay = integrated && integratedRelay(p.id) == null,
        )
    }
    override fun dictionary(): DictionaryView = DictionaryView(terms.toList(), replacements.toList())

    override fun deviceSettings(): DeviceSettingsView = DeviceSettingsView(
        sttMode = deviceText("stt.mode") ?: "remote_only",
        sttRemote = deviceText("stt.remote"),
        sttLanguage = deviceText("stt.language"),
        llmChain = (settings["llm.chain"] as? SettingValue.TextList)?.values ?: listOf("anthropic-fast", "local"),
        uiLanguage = "system",
        llmTimeoutMs = ((settings["llm.timeout_ms"] as? SettingValue.Integer)?.value ?: 2000L).toUInt(),
        sttProviders = providerMaps("stt.providers.").mapNotNull { (id, m) ->
            val kind = m.text("type") ?: return@mapNotNull null
            if (kind !in REMOTE_STT_KINDS) return@mapNotNull null
            SttProviderView(
                id = id, kind = kind, baseUrl = m.text("base_url"), model = m.text("model"),
                keyName = m.text("api_key")?.removePrefix("keychain:")?.takeIf { m.text("api_key")!!.startsWith("keychain:") },
                vocabulary = m.bool("vocabulary") ?: false, zeroRetention = m.bool("zero_retention") ?: false,
            )
        },
        llmProviders = (DEFAULT_LLM_PROVIDERS + providerMaps("llm.providers.").mapNotNull { (id, m) ->
            LlmProviderView(
                id = id, kind = m.text("type") ?: return@mapNotNull null, baseUrl = m.text("base_url"),
                model = m.text("model") ?: return@mapNotNull null,
                keyName = m.text("api_key")?.takeIf { it.startsWith("keychain:") }?.removePrefix("keychain:"),
                timeoutMs = (m["timeout_ms"] as? SettingValue.Integer)?.value?.toUInt(),
            )
        }).associateBy { it.id }.toSortedMap().values.toList(),
        historyEnabled = (settings["history.enabled"] as? SettingValue.Bool)?.value ?: true,
        historyRetentionDays = (settings["history.retention_days"] as? SettingValue.Integer)?.value?.toUInt(),
    )

    // host secrets.rs `api_key_status`: LLM 제공자의 키와, 원격을 쓰는 경로(기기·프로필 `stt.remote`)가 가리키는 원격 STT 의 키.
    override suspend fun apiKeys(): List<ApiKeyView> {
        val remotes = (listOfNotNull(deviceText("stt.remote")) +
            profileKeys.values.mapNotNull { (it["stt.remote"] as? SettingValue.Text)?.value }).toSet()
        val stt = deviceSettings().sttProviders.filter { it.id in remotes && it.keyName != null }
            .groupBy({ it.keyName!! }, { it.id })
        return (referencedKeys.keys + stt.keys).map { name ->
            val state = if (name in keys) KeyState.PRESENT else KeyState.MISSING
            val providers = referencedKeys[name].orEmpty() + stt[name].orEmpty()
            ApiKeyView(
                name = name,
                source = KeySource.KEYCHAIN,
                providers = providers,
                otherServerProviders = emptyList(),
                state = state,
            )
        }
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
        profiles += fakeProfile(id, name ?: id)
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
        val index = profileIndex(id)
        profileKeys[id]?.remove(keyPath)
        // 지운 칸은 기본값을 따른다(프로필 `enabled` 의 기본은 켜짐).
        if (keyPath == "enabled") profiles[index] = profiles[index].copy(enabled = true)
    }

    // config validate.rs: `default` 가 없는 프로필을 가리키면 전체 검증 오류 → ffi error.rs `invalid`, 첫 오류 칸 `default`.
    override suspend fun setDefaultProfile(id: String?) = write("setDefaultProfile") {
        if (id != null && profiles.none { it.id == id }) throw TalkloftException.Config("invalid", "default")
        for (i in profiles.indices) profiles[i] = profiles[i].copy(isDefault = profiles[i].id == id)
    }

    override fun setVadModel(path: String?) {
        vadModel = path
    }

    // ffi session.rs `choose` → core profile.rs `ProfileMatcher`(Android 갈래): 켜진 프로필만, 칩 → 패키지(대소문자를 가림,
    // `window_title` 이 있으면 맞지 않음, 목록 순서상 처음) → `default`.
    override fun chooseProfile(appPackage: String?, profileId: String?): ProfileChoiceView? {
        val enabled = profiles.filter { it.enabled }
        enabled.firstOrNull { it.id == profileId }?.let { return ProfileChoiceView(it.id, ProfileChoiceSource.CHIP) }
        if (appPackage != null) {
            enabled.firstOrNull { p ->
                val keys = profileKeys[p.id].orEmpty()
                val packages = (keys["match.android_package"] as? SettingValue.TextList)?.values.orEmpty()
                val titles = (keys["match.window_title"] as? SettingValue.TextList)?.values.orEmpty()
                titles.isEmpty() && appPackage in packages
            }?.let { return ProfileChoiceView(it.id, ProfileChoiceSource.APP_MATCH) }
        }
        return enabled.firstOrNull { it.isDefault }?.let { ProfileChoiceView(it.id, ProfileChoiceSource.DEFAULT) }
    }

    // ffi session.rs `start`: busy → no_stt → (vad).
    override suspend fun startDictation(request: DictationRequest, listener: DictationListener): Dictation {
        check(!closed) { "closed" }
        if (dictating) throw TalkloftException.NotReady("busy")
        if (!sttReady && integratedRelay(chooseProfile(request.appPackage, request.profileId)?.profileId) == null) {
            throw TalkloftException.NotReady("no_stt")
        }
        startFailure?.let {
            startFailure = null
            throw it
        }
        dictating = true
        val id = "01HFAKE" + (nextUtterance++).toString().padStart(19, '0')
        val choice = chooseProfile(request.appPackage, request.profileId)
        val dictation = FakeDictation(id, request, choice?.profileId, listener)
        lastDictation = dictation
        listener.onState(SessionState.LISTENING)
        return dictation
    }

    // ffi session.rs `report_insert`(D-78): INSERTED 는 insert_unconfirmed·insert_failed → inserted, FAILED 는
    // insert_unconfirmed → insert_failed. 그 밖(없는 발화, 이미 알린 발화)은 false. ULID 가 아니면 Internal(utterance_id).
    override suspend fun reportInsert(utteranceId: String, result: InsertResult): Boolean {
        if (!ULID.matches(utteranceId)) throw TalkloftException.Internal("utterance_id")
        val now = utterances[utteranceId] ?: return false
        val next = when (result) {
            InsertResult.INSERTED -> "inserted".takeIf { now == "insert_unconfirmed" || now == "insert_failed" }
            InsertResult.FAILED -> "insert_failed".takeIf { now == "insert_unconfirmed" }
        } ?: return false
        utterances[utteranceId] = next
        return true
    }

    override fun needsLeadingSpace(beforeCursor: String?, text: DictatedText): Boolean =
        leadingSpace(beforeCursor, text.expose())

    // ffi preview.rs `report`: insert_unconfirmed 만 INSERTED → inserted, FAILED → insert_failed, DISCARDED → cancelled.
    // 바꿨고 되돌린 조각이 있으면 수정 로그. 그 밖(없는 발화, 이미 알린 발화, 기록하지 않은 발화)은 false.
    override suspend fun reportPreview(
        utteranceId: String,
        draft: PreviewDraft,
        result: PreviewResult,
        previewMs: Long,
    ): Boolean {
        if (!ULID.matches(utteranceId)) throw TalkloftException.Internal("utterance_id")
        if (utterances[utteranceId] != "insert_unconfirmed") return false
        utterances[utteranceId] = when (result) {
            PreviewResult.INSERTED -> "inserted"
            PreviewResult.FAILED -> "insert_failed"
            PreviewResult.DISCARDED -> "cancelled"
        }
        val edits = draft.editCount()
        previews[utteranceId] = FakePreviewRecord(previewMs, edits, draft.text().expose().takeIf { edits > 0 })
        return true
    }

    // core preview.rs `segments` 의 줄인 사본: 문장 끝(. ! ? 와 전각) 뒤 공백에서 나누고, 원문도 같이 나눠 조각 수가 같으면
    // 짝짓는다(다르면 원문 전체를 첫 조각에). 실제의 맞추기(LCS)는 흉내 내지 않는다 — 계약 표는 둘이 같게 나누는 글만 쓴다.
    override fun previewDraft(output: DictatedText, input: DictatedText): PreviewDraft {
        val out = sentences(output.expose())
        val inp = sentences(input.expose())
        val originals = if (inp.size == out.size) inp else out.indices.map { if (it == 0) input.expose().trim() else "" }
        return FakePreviewDraft(out.zip(originals))
    }

    override fun pipelineSettings(): PipelineSettingsView =
        PipelineSettingsView(pipelineMode(), relay, relays.map { RelayView(it.key, it.value) })

    // ffi relay.rs `connect`: ID 꼴 → URI → 주소 규칙(쓰기 전에 거절) → 토큰은 키 저장소에, 설정에는 참조와 `pipeline.relay`.
    override suspend fun connectRelay(relayId: String, uri: CharSequence): RelayUseView {
        lateinit var view: RelayUseView
        write("connectRelay") {
            checkRelayId(relayId)
            val (token, baseUrl) = parseRelayUri(uri.toString())
            if (relayUrlProblem(baseUrl)) throw TalkloftException.Config("invalid", "pipeline.relays.$relayId.base_url")
            linkRelay(relayId, baseUrl, token)
        }.also { view = RelayUseView(it, relayKeysRemoved, replacedOther = false) }
        return view
    }

    private fun linkRelay(id: String, baseUrl: String, token: String) {
        val failure = relayLinkFailure.also { relayLinkFailure = null }
        if (failure != null && failure !is TalkloftException.RelayUnfinished) throw failure
        keys.remove("relay-$id")
        relays[id] = baseUrl
        relay = id
        if (failure != null) throw failure
        keys["relay-$id"] = token
        relayTokenUnsendable = false
    }

    // ffi sync.rs `sync_relay_offer`: 연결해야 묻고, 쓸 릴레이가 없으면 `null`.
    override suspend fun syncRelayOffer(): SyncRelayOfferView? {
        val server = sync.serverUrl ?: throw TalkloftException.Sync("not_connected")
        relayOfferFailure?.let { throw it }
        if (!sync.hasRelay) return null
        val disclosure = PipelineDisclosureView(
            relay = relay ?: "home",
            relayHost = hostOf(server),
            sends = PipelineSendsView(audio = true, dictionary = true, styleAndInstructions = true, selectedText = true),
            upstreams = null,
            cloudVendors = emptyList(),
        )
        return SyncRelayOfferView(disclosure, preselected = relay == null, alreadyUsed = inUse())
    }

    override suspend fun syncUseRelay(relayId: String): RelayUseView {
        syncWorkGate?.await()
        val server = sync.serverUrl ?: throw TalkloftException.Sync("not_connected")
        val replaced = relayId in relays && keys["relay-$relayId"] != SYNC_TOKEN
        val written = write("connectRelay") { linkRelay(relayId, server, SYNC_TOKEN) }
        return RelayUseView(written, relayKeysRemoved, replaced)
    }

    // host `sync_relay_in_use`: 쓰는 릴레이의 주소가 동기화 서버이고 그 토큰을 보낼 수 있다.
    private fun inUse(): Boolean {
        val id = relay ?: return false
        return !relayTokenUnsendable && relays[id] == sync.serverUrl && keys["relay-$id"] == SYNC_TOKEN
    }

    override suspend fun syncRelayInUse(): Boolean = inUse()

    override suspend fun syncSharedRelays(): SyncSharedRelays {
        sharedRelaysGate?.await()
        val shared = sharedNow()
        return SyncSharedRelays(shared, if (shared.isEmpty()) emptyList() else relayGatewayUsers)
    }

    private fun sharedNow(): List<String> =
        if (sync.connected) relays.keys.filter { keys["relay-$it"] == SYNC_TOKEN } else emptyList()

    override suspend fun syncDisconnect(force: Boolean): SyncDisconnectView {
        syncWorkGate?.await()
        val cause = relayReleaseFailure
        var released = emptyList<String>()
        if (cause != null) {
            if (!force) return SyncDisconnectView.RelayBlocked(cause, relayGatewayUsers)
        } else {
            released = sharedNow()
            for (id in released) disconnectRelay(id)
        }
        syncDisconnectFailure?.let {
            if (syncDisconnectDropsFirst) sync.disconnect()
            if (released.isEmpty()) throw TalkloftException.Sync(it)
            return SyncDisconnectView.SyncFailed(it, released, if (released.isEmpty()) emptyList() else relayGatewayUsers)
        }
        return SyncDisconnectView.Disconnected(sync.disconnect(), if (released.isEmpty()) emptyList() else relayGatewayUsers)
    }

    // ffi relay.rs `disconnect`: 쓰이던 릴레이면 mode → steps, `pipeline.relay` 지움, 릴레이와 토큰을 지운다.
    override suspend fun disconnectRelay(relayId: String): ApiKeyDeleted {
        var deleted = false
        val result = write("disconnectRelay") {
            // 설정에 있는 릴레이는 꼴과 상관없이 끊는다(가져오기로 들어온 ID). 없는 것만 꼴을 본다.
            if (relayId !in relays) checkRelayId(relayId)
            if (relay == relayId) {
                if (pipelineMode() == "integrated") settings["pipeline.mode"] = SettingValue.Text("steps")
                relay = null
            }
            relays.remove(relayId)
            deleted = keys.remove("relay-$relayId") != null
        }
        return ApiKeyDeleted(deleted, result)
    }

    // ffi relay.rs `check_error`: 모르는 릴레이 → Config(unknown_relay), 토큰 없음 → Auth, 그 밖은 대본 또는 Network(connect).
    override suspend fun checkRelay(relayId: String): RelayCheckView {
        check(!closed) { "closed" }
        if (relayId !in relays) throw TalkloftException.Config("unknown_relay", "pipeline.relays")
        if ("relay-$relayId" !in keys) throw TalkloftException.Auth("keychain:relay-$relayId")
        relayCheckFailure?.let { throw it }
        return relayCheck?.copy(relay = relayId) ?: throw TalkloftException.Network("connect")
    }

    // host relay.rs `pipeline_disclosure`: 통합 처리일 때만. 선택 텍스트는 그 프로필의 `context.selected_text`(기본 참).
    override fun pipelineDisclosure(profileId: String?, check: RelayCheckView?): PipelineDisclosureView? {
        if (profileId != null && profiles.none { it.id == profileId }) throw TalkloftException.Config("no_profile", "")
        val id = integratedRelay(profileId) ?: return null
        val selected = (profileKeys[profileId]?.get("context.selected_text") as? SettingValue.Bool)?.value ?: true
        val upstreams = check?.upstreams
        val vendors = upstreams.orEmpty()
            .mapNotNull { (it.destination as? RelayDestinationView.Cloud)?.vendor }
            .distinct()
        return PipelineDisclosureView(
            relay = id,
            relayHost = hostOf(relays.getValue(id)),
            sends = PipelineSendsView(audio = true, dictionary = true, styleAndInstructions = true, selectedText = selected),
            upstreams = upstreams,
            cloudVendors = vendors,
        )
    }

    // --- 설정 화면(D-75 작업 D) ---

    /** 다음 `checkStt` 들이 돌려줄 결과(원격이 설정돼 있을 때). `null` 이면 `connect_failed`. */
    var sttCheck: SttCheckView? = null

    private var languagePrimary = "ko"
    private var languageMixed = listOf("en")
    private val history = mutableListOf<FakeHistoryRow>()

    /** 시험용: 기록 행 하나를 맨 앞(새것)에 넣고 ID 를 돌려준다. */
    fun addHistory(finalText: String?, status: String = "inserted", appId: String? = "com.example.chat", replaced: String? = finalText): String {
        val id = "01HHXTR" + (nextUtterance++).toString().padStart(19, '0')
        history.add(0, FakeHistoryRow(id, 1_700_000_000_000L + history.size, appId, null, status, "raw", replaced, finalText))
        return id
    }

    /** 시험용: 그 행에 고친 글이 남았는가(값은 싣지 않는다). */
    fun historyCorrected(id: String): Boolean = history.firstOrNull { it.id == id }?.corrected != null

    // host stt_disclosure.rs: 그 프로필의 원격(프로필 `stt.remote` → 기기), 방식이 local 이면 없음. 회사·보존은 종류로.
    override fun sttDisclosure(profileId: String?): SttDisclosureView? {
        val keys = if (profileId != null) {
            if (profiles.none { it.id == profileId }) throw TalkloftException.Config("no_profile", "")
            profileKeys[profileId].orEmpty()
        } else emptyMap()
        val mode = (keys["stt.mode"] as? SettingValue.Text)?.value ?: deviceText("stt.mode") ?: "remote_only"
        if (mode == "local") return null
        val id = (keys["stt.remote"] as? SettingValue.Text)?.value ?: deviceText("stt.remote") ?: return null
        val p = deviceSettings().sttProviders.firstOrNull { it.id == id } ?: return null
        val cloud = p.kind != "openai_compatible"
        val host = p.baseUrl?.let(::hostOf) ?: when (p.kind) {
            "deepgram" -> "api.deepgram.com"
            "elevenlabs" -> "api.elevenlabs.io"
            else -> null
        }
        val loopback = host == "localhost" || host == "127.0.0.1" || host == "::1"
        return SttDisclosureView(
            provider = id,
            destination = when {
                cloud -> SttDestinationView.Cloud(p.kind)
                loopback -> SttDestinationView.ThisDevice
                else -> SttDestinationView.OwnServer
            },
            host = host,
            audio = !loopback,
            vocabulary = p.vocabulary,
            selectionTerms = false,
            context = !cloud,
            retention = when {
                p.kind == "deepgram" || (p.kind == "elevenlabs" && p.zeroRetention) -> RetentionView.NOT_STORED
                cloud -> RetentionView.VENDOR_POLICY
                else -> RetentionView.UNKNOWN
            },
        )
    }

    // ffi screens.rs `check_stt`: 확인할 원격이 없으면 not_configured, 있으면 대본(없으면 connect_failed).
    override suspend fun checkStt(remote: String?): SttCheckView {
        check(!closed) { "closed" }
        val id = remote ?: deviceText("stt.remote")
        if (id == null || deviceSettings().sttProviders.none { it.id == id }) return SttCheckView("not_configured", null)
        return sttCheck ?: SttCheckView("connect_failed", null)
    }

    // ffi screens.rs `language_settings`: 내장 팩 ko(안정, 혼용 en)·en(실험), 안정 팩 먼저.
    override fun languageSettings(): LanguageSettingsView = LanguageSettingsView(
        primary = languagePrimary,
        mixed = languageMixed,
        packs = listOf(
            LanguagePackView("ko", "한국어", "Korean", "한국어", imported = false, experimental = false, mixedOptions = listOf("en")),
            LanguagePackView("en", "영어", "English", "English", imported = false, experimental = true, mixedOptions = emptyList()),
        ),
    )

    // ffi core.rs `set_dictation_language`: 없는 팩은 쓰기 전에 invalid/language.primary, 그 팩에 없는 혼용은 검증 거절.
    override suspend fun setDictationLanguage(primary: String, mixed: List<String>) = write("setDictationLanguage") {
        val pack = languageSettings().packs.firstOrNull { it.id == primary }
            ?: throw TalkloftException.Config("invalid", "language.primary")
        if (mixed.any { it !in pack.mixedOptions }) throw TalkloftException.Config("invalid", "language.mixed")
        languagePrimary = primary
        languageMixed = mixed
    }

    override suspend fun history(limit: Int): List<HistoryEntry> = history.take(limit.coerceIn(0, 500)).map { it.entry() }

    override suspend fun historyDetail(utteranceId: String): HistoryDetail? {
        if (!ULID.matches(utteranceId)) throw TalkloftException.Internal("utterance_id")
        val row = history.firstOrNull { it.id == utteranceId } ?: return null
        return HistoryDetail(
            row.entry(), row.raw?.let(::FakeDictatedText), row.replaced?.let(::FakeDictatedText),
            row.final?.let(::FakeDictatedText), row.corrected?.let(::FakeDictatedText),
            sttProvider = "home", sttModel = null, llmProvider = null, llmModel = null, audioMs = 1200, latencyMs = 800,
        )
    }

    override suspend fun deleteHistory(utteranceId: String): Boolean {
        if (!ULID.matches(utteranceId)) throw TalkloftException.Internal("utterance_id")
        return history.removeAll { it.id == utteranceId }
    }

    // ffi screens.rs `save_correction`: 빈 글 → empty_text, 없는 발화 → no_utterance, 보이는 결과와 같으면 false.
    override suspend fun saveCorrection(utteranceId: String, text: CharSequence): Boolean {
        if (!ULID.matches(utteranceId)) throw TalkloftException.Internal("utterance_id")
        val value = text.toString()
        if (value.isBlank()) throw TalkloftException.Config("empty_text", "")
        val row = history.firstOrNull { it.id == utteranceId } ?: throw TalkloftException.Config("no_utterance", "")
        if (row.shown() == value) return false
        row.corrected = value
        return true
    }

    override suspend fun diagnosticsSettings(): List<DiagnosticsFile> = listOf(
        DiagnosticsFile("config.yaml", FakeDictatedText("version: 1\n")),
        DiagnosticsFile("profiles.yaml", FakeDictatedText("version: 1\n")),
        DiagnosticsFile("dictionary.yaml", FakeDictatedText("version: 1\n")),
    )

    private fun deviceText(key: String): String? = (settings[key] as? SettingValue.Text)?.value

    /** `stt.providers.<id>` 처럼 맵 값으로 쓴 칸(ID 순). */
    private fun providerMaps(prefix: String): List<Pair<String, Map<String, SettingValue>>> = settings.entries
        .filter { it.key.startsWith(prefix) && '.' !in it.key.removePrefix(prefix) }
        .mapNotNull { (k, v) -> (v as? SettingValue.Map)?.let { k.removePrefix(prefix) to it.entries.associate { e -> e.key to e.value } } }
        .sortedBy { it.first }

    private fun Map<String, SettingValue>.text(key: String) = (this[key] as? SettingValue.Text)?.value
    private fun Map<String, SettingValue>.bool(key: String) = (this[key] as? SettingValue.Bool)?.value

    override fun close() {
        closed = true
    }

    private fun pipelineMode(): String = (settings["pipeline.mode"] as? SettingValue.Text)?.value ?: "steps"

    // config pipeline.rs `integrated_relay`: 프로필 `pipeline.mode`(없으면 기기 값)가 integrated 이고 `pipeline.relay` 가 있을 때.
    private fun integratedRelay(profileId: String?): String? {
        val profileMode = (profileKeys[profileId]?.get("pipeline.mode") as? SettingValue.Text)?.value
        if ((profileMode ?: pipelineMode()) != "integrated") return null
        return relay?.takeIf { it in relays }
    }

    /** 가짜 받아쓰기 한 번. */
    inner class FakeDictation internal constructor(
        override val utteranceId: String,
        val request: DictationRequest,
        private val profileId: String?,
        private val listener: DictationListener,
    ) : Dictation {
        var fedBytes = 0L
            private set
        var cancelled = false
            private set
        private var done = false

        /** 시험용: 두면 다음 feed 들이 이것을 던진다(닫힌 uniffi 객체 흉내). */
        var throwOnFeed: Exception? = null

        override fun feed(pcm16le: ByteArray, sampleRate: Int) {
            throwOnFeed?.let { throw it }
            if (pcm16le.size % 2 != 0) throw TalkloftException.Internal("pcm_odd_bytes")
            if (done) return
            fedBytes += pcm16le.size
            listener.onLevel(0.5f)
        }

        override suspend fun finish(): DictationResult {
            if (done) throw if (cancelled) TalkloftException.Cancelled() else TalkloftException.Internal("session_finished")
            done = true
            listener.onState(SessionState.TRANSCRIBING)
            processing?.await()
            dictating = false
            if (cancelled) return result(DictationStatus.CANCELLED, null, "cancelled")
            val scripted = nextResult
            nextResult = null
            if (scripted == null) return result(DictationStatus.EMPTY, null, "empty")
            listener.onState(SessionState.CLEANING)
            return DictationResult(
                utteranceId = utteranceId,
                status = scripted.status,
                text = scripted.text?.let(::FakeDictatedText),
                profileId = profileId,
                insertMode = scripted.insertMode,
                pressEnter = scripted.pressEnter,
                sttFailure = scripted.sttFailure,
                recorded = request.recordHistory,
                preview = scripted.preview?.let(::FakePreviewDraft)?.also { lastPreview = it },
                relayOutcome = scripted.relayOutcome,
                relayLimit = scripted.relayLimit,
            ).also { record(if (scripted.status == DictationStatus.INSERT) "insert_unconfirmed" else "failed") }
        }

        override fun cancel() {
            if (cancelled) return
            cancelled = true
            if (!done) {
                // 녹음 중 취소: 바로 놓는다(ffi `cancel` 이 busy 를 놓는 것과 같다).
                done = true
                dictating = false
                record("cancelled")
            }
            processing?.complete(Unit)
        }

        override fun close() {}

        private fun result(status: DictationStatus, text: String?, recordAs: String) = DictationResult(
            utteranceId, status, text?.let(::FakeDictatedText), profileId, InsertMode.AUTO, false, null, request.recordHistory,
        ).also { record(recordAs) }

        private fun record(status: String) {
            if (request.recordHistory) utterances[utteranceId] = status
        }
    }

    // config pipeline.rs `relay_id_problem`(ffi relay.rs `checked_relay_id`): 영문 소문자·숫자·`-`·`_`, 1~32자.
    private fun checkRelayId(id: String) {
        if (!RELAY_ID.matches(id)) throw TalkloftException.Config("relay_id", "pipeline.relays")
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
        SYNCED_WRITES[name]?.let(sync::changed)
        return SettingsWriteResult(applied = true, assemblyCode = null, warningPaths = emptyList(), keyProblemProviders = emptyList())
    }

    override fun syncStatus(): SyncStatusView = sync.status()
    override suspend fun syncConnect(input: CharSequence): SyncStatusView = sync.connect(input)
    override suspend fun syncConnectRecovery(link: CharSequence, passphrase: CharSequence): SyncStatusView =
        sync.connectRecovery(link, passphrase)
    override fun syncLeaveFlow(): Boolean = sync.leaveFlow()
    override suspend fun syncPreviewFirst(): FirstSyncView = sync.previewFirst()
    override suspend fun syncFirst(mode: FirstSyncMode): SyncRunView = sync.first(mode)
    override suspend fun syncNow(): SyncRunView = sync.runNow()
    override suspend fun syncOn(trigger: SyncTrigger): SyncRunView? = sync.on(trigger)
    override suspend fun syncSetScope(scope: SyncScope, enabled: Boolean): SyncStatusView = sync.setScope(scope, enabled)
    override suspend fun syncSetRecovery(passphrase: CharSequence) = sync.setRecovery(passphrase)
    override suspend fun syncLinkCode(): SyncLinkCode = sync.linkCode()
    override suspend fun syncDevices(): SyncDevicesView = sync.deviceList()
    override suspend fun syncRevoke(deviceId: String) = sync.revoke(deviceId)
    override suspend fun syncRotateKey(passphrase: CharSequence?): SyncRotateView = sync.rotate(passphrase)
    override suspend fun syncRecoverKey(passphrase: CharSequence): SyncUnlockView = sync.recoverKey(passphrase)

    companion object {
        /** 동기화되는 몫을 바꾸는 쓰기(sync scope.rs: 프로필·사전, 받아쓰기 언어는 사전 몫의 문서 행). */
        private val SYNCED_WRITES = mapOf(
            "addTerm" to SyncScope.DICTIONARY,
            "removeTerm" to SyncScope.DICTIONARY,
            "putReplacement" to SyncScope.DICTIONARY,
            "removeReplacement" to SyncScope.DICTIONARY,
            "setDictationLanguage" to SyncScope.DICTIONARY,
            "addProfile" to SyncScope.PROFILES,
            "removeProfile" to SyncScope.PROFILES,
            "setProfileKey" to SyncScope.PROFILES,
            "removeProfileKey" to SyncScope.PROFILES,
            "setDefaultProfile" to SyncScope.PROFILES,
        )
        private val ULID = Regex("^[0-7][0-9A-HJKMNP-TV-Z]{25}$")
        /** 가짜 동기화 기기 토큰. */
        private const val SYNC_TOKEN = "fake-sync-device-token"
        private val RELAY_ID = Regex("^[a-z0-9_-]{1,32}$")
        private val RELAY_TOKEN = Regex("^[A-Za-z0-9_-]{16,128}$")
        private val REMOTE_STT_KINDS = setOf("openai_compatible", "deepgram", "elevenlabs")

        /** config.android.yaml 의 LLM 제공자(실제 새 core 의 처음 값). */
        private val DEFAULT_LLM_PROVIDERS = listOf(
            LlmProviderView("anthropic-fast", "anthropic", null, "claude-haiku-5-5", "anthropic", 2000u),
            LlmProviderView("local", "openai_compatible", "http://localhost:11434/v1", "gemma4:e4b", null, null),
            LlmProviderView("openai-fast", "openai_compatible", "https://api.openai.com/v1", "<빠른 소형 등급 모델>", "openai", null),
        )

        /** 가짜 파사드의 프로필 하나(표시 칸은 [profiles] 가 채운다). */
        fun fakeProfile(id: String, name: String = id, isDefault: Boolean = false) = ProfileView(
            id = id, name = name, enabled = true, style = null, isDefault = isDefault,
            androidPackages = emptyList(), hasWindowTitle = false, localStt = false, integrated = false,
            integratedWithoutRelay = false,
        )

        /** relay-proto `ConnectUri::parse` 의 사본: (토큰, 주소). 거절은 `Config(relay_uri_<까닭>)`. */
        private fun parseRelayUri(uri: String): Pair<String, String> {
            fun refuse(code: String): Nothing = throw TalkloftException.Config("relay_uri_$code", "")
            val rest = uri.trim().removePrefix("talkloft-relay:").takeIf { it.length != uri.trim().length } ?: refuse("scheme")
            val version = rest.substringBefore(':', "").toUIntOrNull() ?: refuse("version")
            if (version > 1u) refuse("newer")
            if (version == 0u) refuse("version")
            val afterVersion = rest.substringAfter(':')
            if (':' !in afterVersion) refuse("token")
            val token = afterVersion.substringBefore(':')
            val baseUrl = afterVersion.substringAfter(':')
            if (!RELAY_TOKEN.matches(token)) refuse("token")
            val authority = baseUrl.removePrefix("https://").removePrefix("http://")
                .takeIf { baseUrl.startsWith("https://") || baseUrl.startsWith("http://") }
                ?.split('/', '?', '#')?.first() ?: refuse("address")
            if (authority.isEmpty() || '@' in authority || authority.any { it.isWhitespace() }) refuse("address")
            return token to baseUrl.trimEnd('/')
        }

        /** config pipeline.rs `relay_url_problem` 의 사본: `http` 는 루프백·사설망 IP(Tailscale 포함)만. */
        private fun relayUrlProblem(url: String): Boolean {
            if (url.startsWith("https://")) return hostOf(url).isEmpty()
            val host = hostOf(url)
            if (host.equals("localhost", ignoreCase = true)) return false
            if (':' in host) {
                val first = host.substringBefore(':').ifEmpty { "0" }.toIntOrNull(16) ?: return true
                return !(host == "::1" || (first and 0xfe00) == 0xfc00)
            }
            val octets = host.split('.').map { it.toIntOrNull() ?: return true }
            if (octets.size != 4 || octets.any { it !in 0..255 }) return true
            val (a, b) = octets
            val private = a == 127 || a == 10 || (a == 172 && b in 16..31) || (a == 192 && b == 168) ||
                (a == 100 && b in 64..127)
            return !private
        }

        /** 주소의 호스트(`[v6]` 는 괄호 안). */
        private fun hostOf(url: String): String {
            val authority = url.substringAfter("://").split('/', '?', '#').first()
            return if (authority.startsWith("[")) authority.drop(1).substringBefore(']') else authority.substringBefore(':')
        }
        private val SENTENCE_END = Regex("(?<=[.!?。！？])\\s+")

        private fun sentences(text: String): List<String> =
            text.trim().split(SENTENCE_END).filter { it.isNotBlank() }

        /**
         * host dictation.rs `needs_leading_space` 의 사본(FakeContractTest 가 실제와 맞댄다): 커서 앞 글자가 글자·숫자이고
         * 넣을 글이 공백·문장부호로 시작하지 않으면 붙인다.
         */
        fun leadingSpace(beforeCursor: String?, text: String): Boolean {
            if (beforeCursor.isNullOrEmpty() || text.isEmpty()) return false
            val before = beforeCursor.codePointBefore(beforeCursor.length)
            val first = text.codePointAt(0)
            return Character.isLetterOrDigit(before) && !Character.isWhitespace(first) && !isPunctuation(first)
        }

        private fun isPunctuation(c: Int): Boolean =
            (c < 0x80 && c.toChar() in "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~") ||
                c in 0x2000..0x206F || c in 0x3000..0x303F ||
                c in 0xFF01..0xFF0F || c in 0xFF1A..0xFF20 || c in 0xFF3B..0xFF40 || c in 0xFF5B..0xFF65

        // ffi core.rs 의 같은 이름 상수와 같게 둔다.
        private val DESKTOP_ONLY_DEVICE_KEYS = listOf(
            "hotkeys", "logging.content_debug_until", "history.keep_recent_audio", "history.keep_audio",
        )
        private val DESKTOP_ONLY_PROFILE_KEYS = listOf("hotkey", "output")
        private val CONTENT_PROFILE_KEYS = listOf("llm.instructions")

        /** ffi core.rs `touches`: 그 칸이거나 그 아래, 또는 그 조상. 빈 경로는 보지 않는다. */
        private fun touches(path: String, keys: List<String>): Boolean {
            if (path.isEmpty()) return false
            val segs = path.split('.')
            return keys.any { key ->
                val k = key.split('.')
                segs.take(k.size) == k || k.take(segs.size) == segs
            }
        }
    }
}

/** [FakeTalkloft.nextResult] 의 대본. */
class FakeResult(
    val text: String?,
    val status: DictationStatus = if (text != null) DictationStatus.INSERT else DictationStatus.FAILED,
    val insertMode: InsertMode = InsertMode.AUTO,
    val pressEnter: Boolean = false,
    val sttFailure: String? = null,
    /** 두면 결과가 미리보기 띠를 연다(Rust 가 `output.mode` 로 정한 것의 대본): (정리본 조각, 원문) 목록. */
    val preview: List<Pair<String, String>>? = null,
    /** 통합 처리 발화의 결과 대본(`ok`·`fallback_<분류>`). 단계별이면 `null`. */
    val relayOutcome: String? = null,
    /** 릴레이 한도 알림의 대본. */
    val relayLimit: RelayLimit? = null,
)

/** 가짜 파사드가 `reportPreview` 로 받은 것. `correctedText` 는 되돌린 조각이 있을 때만. */
class FakePreviewRecord(val previewMs: Long, val editCount: Int, val correctedText: String?) {
    override fun toString(): String = "FakePreviewRecord(previewMs=$previewMs, editCount=$editCount)"
}

/**
 * 가짜 파사드의 [PreviewDraft]: (정리본, 원문) 조각을 공백 하나로 잇는다. 오가기 규칙은 ffi preview.rs 와 같다 — 원문이 있고
 * 정리본과 다를 때만 오간다.
 */
class FakePreviewDraft(segments: List<Pair<String, String>>) : PreviewDraft {
    private val initial = segments.map { it.first }
    private val originals = segments.map { it.second }
    private val reverted = BooleanArray(segments.size)

    var closed = false
        private set

    override fun segments(): List<PreviewSegment> = initial.indices.map { i ->
        PreviewSegment(
            text = FakeDictatedText(current(i)),
            original = FakeDictatedText(originals[i]),
            reverted = reverted[i],
            revertible = revertible(i),
            marked = false,
        )
    }

    override fun toggle(index: Int): Boolean {
        if (index !in initial.indices || !revertible(index)) return false
        reverted[index] = !reverted[index]
        return true
    }

    override fun text(): DictatedText = FakeDictatedText(initial.indices.joinToString(" ") { current(it) })

    override fun editCount(): Int = reverted.count { it }

    override fun close() {
        closed = true
    }

    override fun toString(): String = "PreviewDraft"

    private fun current(i: Int) = if (reverted[i]) originals[i] else initial[i]

    private fun revertible(i: Int) = originals[i].isNotEmpty() && originals[i] != initial[i]
}

/** 가짜 파사드의 [DictatedText]. */
class FakeDictatedText(private val value: String) : DictatedText {
    override fun expose(): String = value
    override fun charLen(): Int = value.codePointCount(0, value.length)
    override fun toString(): String = "DictatedText(chars=${charLen()})"
}

/** 가짜 파사드의 기록 행. */
internal class FakeHistoryRow(
    val id: String,
    val createdAtMs: Long,
    val appId: String?,
    val profileId: String?,
    val status: String,
    val raw: String?,
    val replaced: String?,
    val final: String?,
    var corrected: String? = null,
) {
    fun shown(): String? = corrected ?: final ?: replaced

    fun entry() = HistoryEntry(id, createdAtMs, appId, profileId, status, shown()?.let(::FakeDictatedText), corrected != null)

    override fun toString(): String = "FakeHistoryRow($id)"
}
