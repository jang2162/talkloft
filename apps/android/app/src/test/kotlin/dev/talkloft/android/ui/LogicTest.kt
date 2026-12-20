package dev.talkloft.android.ui

import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.android.R
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.KeySource
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.LlmProviderView
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.RelayView
import dev.talkloft.ffi.SettingEntry
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SttProviderView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 화면의 판정 조각(JVM): 준비 상태, 첫 실행 단계, 제공자 칸 → 쓰기, 패키지 이름, 오류 코드 → 문구. */
class LogicTest {
    private fun settings(
        remote: String? = null,
        stt: List<SttProviderView> = emptyList(),
        chain: List<String> = listOf("anthropic-fast", "local"),
        llm: List<LlmProviderView> = listOf(LlmProviderView("anthropic-fast", "anthropic", null, "claude-haiku-5-5", "anthropic", 2000u)),
    ) = DeviceSettingsView(
        sttMode = "remote_only", sttRemote = remote, sttLanguage = "ko", llmChain = chain, uiLanguage = "system",
        llmTimeoutMs = 2000u, sttProviders = stt, llmProviders = llm, historyEnabled = true, historyRetentionDays = null,
    )

    private val home = SttProviderView("home", "openai_compatible", "http://100.64.0.10:8080/v1", "whisper", null, false, false)
    private val steps = PipelineSettingsView("steps", null, emptyList())

    // --- 준비 상태 ---

    @Test
    fun readinessListsWhatIsMissingInStepOrder() {
        val all = readiness(ReadinessInput(false, false, settings(), steps, emptyList(), relayReachable = false))
        assertEquals(
            listOf(ReadinessItem.KEYBOARD_OFF, ReadinessItem.MIC_PERMISSION, ReadinessItem.NO_STT, ReadinessItem.RELAY_UNREACHABLE),
            all,
        )
        assertEquals(emptyList<ReadinessItem>(), readiness(ReadinessInput(true, true, settings("home", listOf(home)), steps, emptyList(), null)))
    }

    @Test
    fun aRemoteThatPointsNowhereIsNoSttAndAnIntegratedRelayCounts() {
        assertFalse(hasStt(settings("ghost", listOf(home)), steps))
        val relay = PipelineSettingsView("integrated", "home", listOf(RelayView("home", "https://r.example")))
        assertTrue(hasStt(settings(), relay))
        // 연결은 했지만 통합 처리를 켜지 않았으면 STT 가 아니다(단계별 폴백에 칸이 없다).
        assertFalse(hasStt(settings(), relay.copy(mode = "steps")))
    }

    @Test
    fun keyStatesBecomeReadinessItems() {
        val dg = SttProviderView("dg", "deepgram", null, null, "stt-dg", false, false)
        val keys = listOf(
            ApiKeyView("stt-dg", KeySource.KEYCHAIN, listOf("dg"), emptyList(), KeyState.MISSING),
            ApiKeyView("anthropic", KeySource.KEYCHAIN, listOf("anthropic-fast"), emptyList(), KeyState.UNREADABLE),
        )
        assertEquals(
            listOf(ReadinessItem.STT_KEY_MISSING, ReadinessItem.KEY_UNREADABLE),
            readiness(ReadinessInput(true, true, settings("dg", listOf(dg)), steps, keys, null)),
        )
    }

    /** D-93: 다른 서버에서 받은 토큰은 「키 없음」·「닿지 않음」이 아니라 다시 연결로 알린다. */
    @Test
    fun aTokenFromAnotherServerAsksToReconnectInsteadOfForAKey() {
        val dg = SttProviderView("dg", "deepgram", null, null, "relay-home", false, false)
        val keys = listOf(ApiKeyView("relay-home", KeySource.KEYCHAIN, listOf("dg"), listOf("dg"), KeyState.OTHER_SERVER))
        for (input in listOf(
            ReadinessInput(true, true, settings("dg", listOf(dg)), steps, keys, null),
            ReadinessInput(true, true, settings("dg", listOf(dg)), steps, emptyList(), null, relayKeyCode = "token_other_server"),
        )) {
            assertEquals(listOf(ReadinessItem.KEY_OTHER_SERVER), readiness(input))
        }
        assertEquals(Dest.Relay, ReadinessItem.KEY_OTHER_SERVER.target)
        val expected = R.string.err_token_other_server
        assertEquals(expected, readinessText(ReadinessItem.KEY_OTHER_SERVER))
        assertEquals(expected, errorMessage(TalkloftException.Config("token_other_server", "")).resId)
        assertEquals(expected, sttCheckMessage("token_other_server", null).resId)
    }

    /** D-94·D-93: 앱이 쓰는 이름과 읽지 못한 릴레이 토큰은 「키 없음」·「다시 넣기」가 아니다. */
    @Test
    fun reservedNamesAndUnreadableTokensHaveTheirOwnLines() {
        val cases = listOf(
            Triple(KeyState.RESERVED, "secret_name_reserved", R.string.err_secret_name_reserved),
            Triple(KeyState.TOKEN_UNREADABLE, "token_unreadable", R.string.err_token_unreadable),
        )
        val dg = SttProviderView("dg", "deepgram", null, null, "relay-home", false, false)
        for ((state, code, text) in cases) {
            val keys = listOf(ApiKeyView("relay-home", KeySource.KEYCHAIN, listOf("dg"), emptyList(), state))
            val items = readiness(ReadinessInput(true, true, settings("dg", listOf(dg)), steps, keys, null))
            assertEquals(listOf(text), items.map(::readinessText))
            assertEquals(text, keyStateText(keys, "relay-home", "dg"))
            assertEquals(text, errorMessage(TalkloftException.Config(code, "")).resId)
            assertEquals(text, sttCheckMessage(code, null).resId)
        }
    }

    /** 같은 키를 쓰는 제공자 가운데 어긋난 것에만 다시 연결하라고 한다(D-93). */
    @Test
    fun onlyTheProviderPointingElsewhereIsToldToReconnect() {
        val keys = listOf(ApiKeyView("relay-home", KeySource.KEYCHAIN, listOf("gate", "gw"), listOf("gate"), KeyState.OTHER_SERVER))
        assertEquals(R.string.err_token_other_server, keyStateText(keys, "relay-home", "gate"))
        assertEquals(R.string.key_present, keyStateText(keys, "relay-home", "gw"))
    }

    /** 사본을 지워 키를 잃은 제공자를 알리고, 끊은 릴레이가 없으면 릴레이 문장은 뺀다. */
    @Test
    fun disconnectingSyncNamesTheProvidersThatLostTheirKey() {
        val done = syncDisconnectMessages(SyncDisconnectView.Disconnected(true, listOf("gw")), force = false)
        assertEquals(listOf(R.string.sync_disconnect_done, R.string.sync_disconnect_keys_removed), done.map { it.resId })
        val failed = syncDisconnectMessages(SyncDisconnectView.SyncFailed("network", emptyList(), listOf("gw")), force = false)
        assertEquals(R.string.sync_disconnect_keys_removed, failed.last().resId)
        assertFalse(failed.any { it.resId == R.string.sync_disconnect_sync_failed })
    }

    /** 예약 이름 줄은 그 이름을 쓰는 화면으로 간다(D-94). */
    @Test
    fun aReservedNameLineOpensTheScreenThatUsesTheName() {
        val dg = SttProviderView("dg", "deepgram", null, null, "stt-dg", false, false)
        val llm = LlmProviderView("gate", "openai_compatible", null, "m", "talkloft-sync-key", null)
        val keys = listOf(ApiKeyView("talkloft-sync-key", KeySource.KEYCHAIN, listOf("gate"), emptyList(), KeyState.RESERVED))
        val base = settings("dg", listOf(dg))
        val withLlm = base.copy(llmProviders = listOf(llm))
        assertEquals(
            listOf(Dest.Llm),
            readiness(ReadinessInput(true, true, withLlm, steps, keys, null)).map { it.target },
        )
        assertEquals(
            listOf(Dest.Relay),
            readiness(ReadinessInput(true, true, base, steps, emptyList(), null, relayKeyCode = "secret_name_reserved"))
                .map { it.target },
        )
    }

    // --- 첫 실행 ---

    @Test
    fun aNewDatabaseGetsTheFullGuideWithoutTheStepsAlreadyDone() {
        val s = OnboardingState.fresh(settingsCreated = true)
        assertEquals(OnboardingMode.FULL, s.mode)
        assertEquals(
            listOf(OnboardingStep.DATA, OnboardingStep.MIC, OnboardingStep.PROCESSING, OnboardingStep.SYNC, OnboardingStep.TRY),
            visibleSteps(s.mode, keyboardEnabled = true, micGranted = false, hasStt = true),
        )
        // 동기화 단계(선택)는 D-75 작업 E 가 켰다. 끄는 길(syncAvailable)은 남는다.
        assertTrue(SYNC_STEP_AVAILABLE)
        assertFalse(OnboardingStep.SYNC in visibleSteps(s.mode, false, false, false, syncAvailable = false))
    }

    @Test
    fun anExistingDatabaseOnlyAsksForWhatIsMissing() {
        val s = OnboardingState.fresh(settingsCreated = false)
        assertEquals(OnboardingMode.MISSING_ONLY, s.mode)
        assertEquals(listOf(OnboardingStep.KEYBOARD), visibleSteps(s.mode, keyboardEnabled = false, micGranted = true, hasStt = true))
        assertEquals(emptyList<OnboardingStep>(), visibleSteps(s.mode, true, true, true))
        assertFalse(shouldOpenOnboarding(s, emptyList()))
    }

    /** 끝나야 하는 단계는 끝났을 때만 「다음」이다. 안내만 하는 단계(데이터가 가는 곳·해 보기)는 늘 「다음」이다. */
    @Test
    fun nextNeedsTheStepDone() {
        val none = StepFacts(keyboardEnabled = false, micGranted = false, hasStt = false, syncConnected = false)
        for (step in OnboardingStep.entries) {
            val guideOnly = step == OnboardingStep.DATA || step == OnboardingStep.TRY
            assertEquals(step.name, guideOnly, stepDone(step, none))
        }
        assertTrue(stepDone(OnboardingStep.KEYBOARD, none.copy(keyboardEnabled = true)))
        assertTrue(stepDone(OnboardingStep.MIC, none.copy(micGranted = true)))
        assertTrue(stepDone(OnboardingStep.PROCESSING, none.copy(hasStt = true)))
        assertTrue(stepDone(OnboardingStep.SYNC, none.copy(syncConnected = true)))
        assertFalse(stepDone(OnboardingStep.KEYBOARD, none.copy(micGranted = true, hasStt = true, syncConnected = true)))
    }

    @Test
    fun theGuideReopensAtTheFirstUnrecordedStepAndEndsAtTheLast() {
        val steps = listOf(OnboardingStep.DATA, OnboardingStep.KEYBOARD, OnboardingStep.TRY)
        var s = OnboardingState.fresh(true)
        assertEquals(OnboardingStep.DATA, firstOpenStep(steps, s))
        s = s.record(OnboardingStep.DATA, StepRecord.DONE).record(OnboardingStep.KEYBOARD, StepRecord.SKIPPED)
        assertEquals(OnboardingStep.TRY, firstOpenStep(steps, s))
        s = s.record(OnboardingStep.TRY, StepRecord.DONE)
        assertEquals(OnboardingStep.TRY, firstOpenStep(steps, s))
        assertTrue(shouldOpenOnboarding(s, steps))
        assertFalse(shouldOpenOnboarding(s.copy(completed = true), steps))
    }

    // --- 음성 인식 칸 ---

    @Test
    fun aNewOwnServerIsOneMapAndThenTheRemote() {
        val form = SttForm(SttKind.OWN_SERVER, " http://100.64.0.10:8080/v1 ", "whisper", vocabulary = false, zeroRetention = false, newKey = true)
        val plan = sttPlan(settings(), form, keyPresent = false).getOrThrow()
        assertEquals("remote", plan.providerId)
        assertEquals("stt-remote", plan.keyName)
        assertEquals(
            listOf(
                SettingWrite(
                    "stt.providers.remote",
                    SettingValue.Map(
                        listOf(
                            SettingEntry("type", SettingValue.Text("openai_compatible")),
                            SettingEntry("base_url", SettingValue.Text("http://100.64.0.10:8080/v1")),
                            SettingEntry("model", SettingValue.Text("whisper")),
                            SettingEntry("api_key", SettingValue.Text("keychain:stt-remote")),
                        ),
                    ),
                ),
                SettingWrite("stt.remote", SettingValue.Text("remote")),
            ),
            plan.writes,
        )
    }

    @Test
    fun anUnchangedProviderWritesNothingAndAChangedFieldWritesOnlyThatField() {
        val s = settings("home", listOf(home))
        val same = SttForm.of(s)
        assertEquals(emptyList<SettingWrite>(), sttPlan(s, same, false).getOrThrow().writes)
        assertNull(sttPlan(s, same, false).getOrThrow().keyName)
        val plan = sttPlan(s, same.copy(model = "large-v3", vocabulary = true), false).getOrThrow()
        assertEquals(
            listOf(
                SettingWrite("stt.providers.home.model", SettingValue.Text("large-v3")),
                SettingWrite("stt.providers.home.vocabulary", SettingValue.Bool(true)),
            ),
            plan.writes,
        )
        // 비운 칸은 지운다(기본값으로) — 클라우드의 모델은 생략할 수 있다.
        val dg = SttProviderView("dg", "deepgram", null, "nova-3", "stt-dg", false, false)
        val cloud = settings("dg", listOf(dg))
        assertEquals(
            listOf(SettingWrite("stt.providers.dg.model", null)),
            sttPlan(cloud, SttForm.of(cloud).copy(model = " "), keyPresent = true).getOrThrow().writes,
        )
    }

    @Test
    fun aCloudProviderNeedsAKeyAndSwitchingKindMakesANewProvider() {
        val s = settings("home", listOf(home))
        val noKey = SttForm(SttKind.DEEPGRAM, "", "", false, false, newKey = false)
        assertEquals(FormProblem.KEY_REQUIRED, (sttPlan(s, noKey, false).exceptionOrNull() as FormError).problem)
        val plan = sttPlan(s, noKey.copy(newKey = true, zeroRetention = true), false).getOrThrow()
        assertEquals("deepgram", plan.providerId)
        assertEquals("stt-deepgram", plan.keyName)
        val map = plan.writes.first().value as SettingValue.Map
        // 무보존은 ElevenLabs 에만 쓴다(config.md: 다른 종류에 쓰면 오류).
        assertFalse(map.entries.any { it.key == "zero_retention" })
        assertEquals(SettingWrite("stt.remote", SettingValue.Text("deepgram")), plan.writes.last())
        val own = SttForm(SttKind.OWN_SERVER, "", "m", false, false, false)
        assertEquals(FormProblem.BASE_URL_REQUIRED, (sttPlan(s, own, false).exceptionOrNull() as FormError).problem)
    }

    // --- 정리(LLM) 칸 ---

    @Test
    fun choosingNoLlmEmptiesTheChainAndAnthropicKeepsItsProvider() {
        assertEquals(LlmChoice.ANTHROPIC, LlmChoice.of(listOf("anthropic-fast", "local")))
        assertNull(LlmChoice.of(listOf("local")))
        assertEquals(LlmChoice.NONE, LlmChoice.of(emptyList()))
        val s = settings()
        assertEquals(
            listOf(SettingWrite("llm.chain", SettingValue.TextList(emptyList()))),
            llmPlan(s, LlmForm(LlmChoice.NONE, "", "", "2000", false)).getOrThrow().writes,
        )
        val anthropic = llmPlan(s, LlmForm(LlmChoice.ANTHROPIC, "", "claude-haiku-5-5", "2000", newKey = true)).getOrThrow()
        assertEquals(listOf(SettingWrite("llm.chain", SettingValue.TextList(listOf("anthropic-fast")))), anthropic.writes)
        assertEquals("anthropic", anthropic.keyName)
        val own = llmPlan(s, LlmForm(LlmChoice.OWN_SERVER, "http://100.64.0.10:11434/v1", "gemma", "1500", false)).getOrThrow()
        assertEquals("llm.providers.own-llm", own.writes[0].keyPath)
        assertEquals(SettingWrite("llm.chain", SettingValue.TextList(listOf("own-llm"))), own.writes[1])
        assertEquals(SettingWrite("llm.timeout_ms", SettingValue.Integer(1500)), own.writes[2])
        assertEquals(
            FormProblem.TIMEOUT_INVALID,
            (llmPlan(s, LlmForm(LlmChoice.ANTHROPIC, "", "m", "0", false)).exceptionOrNull() as FormError).problem,
        )
    }

    @Test
    fun packageNamesAreDottedJavaIdentifiers() {
        for (ok in listOf("com.kakao.talk", "com.Slack", "a.b", "org.example.app_2")) assertTrue(ok, isPackageName(ok))
        for (bad in listOf("kakao", "com..talk", "1com.app", "com.app ", "com.app.", "카카오.톡")) assertFalse(bad, isPackageName(bad))
    }

    @Test
    fun refusalCodesPickSentencesByCodeAndKeyPath() {
        fun cfg(code: String, path: String = "") = errorMessage(dev.talkloft.ffi.TalkloftException.Config(code, path)).resId
        for (c in listOf("relay_uri_scheme", "relay_uri_version", "relay_uri_token", "relay_uri_address")) {
            assertEquals(c, dev.talkloft.android.R.string.err_relay_uri, cfg(c))
        }
        val keyRequired = errorMessage(dev.talkloft.ffi.TalkloftException.RelayKeyRequired(listOf("dg", "el")))
        assertEquals(dev.talkloft.android.R.string.err_relay_key_required, keyRequired.resId)
        assertEquals("dg, el", keyRequired.args.single())
        for ((code, res) in listOf(
            "relay_not_applied" to dev.talkloft.android.R.string.err_relay_not_applied,
            "relay_token_not_stored" to dev.talkloft.android.R.string.err_relay_token_not_stored,
        )) {
            assertEquals(code, res, errorMessage(dev.talkloft.ffi.TalkloftException.RelayUnfinished(code, null, null, emptyList(), false)).resId)
        }
        assertEquals(dev.talkloft.android.R.string.err_relay_uri_newer, cfg("relay_uri_newer"))
        assertEquals(dev.talkloft.android.R.string.err_invalid_address, cfg("invalid", "pipeline.relays.home.base_url"))
        assertEquals(dev.talkloft.android.R.string.err_invalid, cfg("invalid", "language.primary"))
        assertEquals(dev.talkloft.android.R.string.err_config, cfg("something_new"))
        assertEquals(dev.talkloft.android.R.string.net_unauthorized, errorMessage(dev.talkloft.ffi.TalkloftException.Network("unauthorized")).resId)
        assertEquals(dev.talkloft.android.R.string.err_auth, errorMessage(dev.talkloft.ffi.TalkloftException.Auth("keychain:relay-home")).resId)
        val known = listOf(
            "connected", "auth_failed", "not_found", "server_error", "connect_failed", "timed_out",
            "malformed_response", "missing_key", "invalid_address", "not_configured",
        )
        for (code in known) assertTrue(code, sttCheckMessage(code, 500).resId != dev.talkloft.android.R.string.err_unknown)
        assertEquals(dev.talkloft.android.R.string.err_unknown, sttCheckMessage("later_code", null).resId)
    }
}
