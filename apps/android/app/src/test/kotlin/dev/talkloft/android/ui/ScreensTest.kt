package dev.talkloft.android.ui

import org.junit.Assert.assertNotNull
import dev.talkloft.android.R
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.SyncRelayBlock
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.ffi.FirstSyncMode
import android.content.Context
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.material3.Text
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.ffi.SettingValue
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import dev.talkloft.ffi.ReplacementInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.test.SemanticsMatcher
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.core.app.ActivityOptionsCompat
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assert
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import java.io.File

/**
 * 앱 화면(D-75 「시험과 확인」 화면 층, Robolectric 위 Compose): 키 칸이 `FLAG_SECURE` 를 걸고 저장 뒤 비는 것, 릴레이 연결 뒤 사람이
 * 확인해야 통합 처리를 쓰는 것, 거절 코드 → 문구, 첫 실행 단계 흐름(이동은 설정을 쓰지 않는다), 기록 고치기·지우기, 홈 준비 상태.
 */
@RunWith(AndroidJUnit4::class)
@Config(qualifiers = "en")
class ScreensTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private class FakeDevice(var keyboard: Boolean = true, var mic: Boolean = true) : DeviceProbe {
        val copied = mutableListOf<String>()
        val shared = mutableListOf<String>()
        override fun keyboardEnabled() = keyboard
        override fun keyboardSelected() = keyboard
        override fun micGranted() = mic
        override fun cameraGranted() = false
        override fun openInputMethodSettings() {}
        override fun showInputMethodPicker() {}
        override fun openAppDetails() {}
        override fun openAppLocaleSettings() = true
        override fun launcherApps() = listOf(LauncherApp("com.kakao.talk", "KakaoTalk"))
        override fun copySensitive(text: CharSequence) {
            copied += text.toString()
        }
        override fun share(subject: String, text: String) {
            shared += text
        }
    }

    private val device = FakeDevice()
    private val fake = FakeTalkloft()

    /** 앱이 앞으로 돌아온 횟수(시스템 설정에서 돌아옴). 늘리면 화면이 키보드·권한 상태를 다시 읽는다. */
    private val resumes = MutableStateFlow(0)

    private fun env(): AppEnv {
        val context = compose.activity
        context.getSharedPreferences(OnboardingStore.PREFS, Context.MODE_PRIVATE).edit().clear().commit()
        return AppEnv(
            device = device,
            onboarding = OnboardingStore(context.getSharedPreferences(OnboardingStore.PREFS, Context.MODE_PRIVATE)),
            dataDir = File(context.cacheDir, "nodata"),
            facts = { DiagnosticsFacts("0.4.0", 4000, "debug", 34, "Test", "ready") },
            logLines = { listOf("INFO line") },
            asset = { name -> if (name == Notices.ONNX_LICENSE) "MIT License\nCopyright (c) Microsoft Corporation" else null },
            resumes = resumes,
        )
    }

    private fun secure() = compose.activity.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0

    private fun click(tag: String) = compose.onNodeWithTag(tag).performScrollTo().performClick()

    /** 첫 실행의 아래 고정 줄 단추. 스크롤 영역 밖에 있다. */
    private fun press(tag: String) = compose.onNodeWithTag(tag).performClick()

    private fun type(tag: String, text: String) = compose.onNodeWithTag(tag).performScrollTo().performTextInput(text)

    private fun fieldText(tag: String): String =
        compose.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text.orEmpty()

    @Test
    fun theSttKeyFieldIsSecureWhileShownAndEmptiesAfterSaving() {
        val env = env()
        var shown by mutableStateOf(true)
        compose.setContent { if (shown) SttScreen(fake, env) {} else Text("away") }
        assertTrue("FLAG_SECURE while the key field is shown", secure())
        type("stt_base_url", "http://100.64.0.10:8080/v1")
        type("stt_model", "whisper-large-v3-turbo")
        type("stt_key", "sk-CANARY-0001")
        click("stt_save")
        compose.waitForIdle()
        assertEquals(SettingValue.Text("remote"), fake.setting("stt.remote"))
        assertTrue(fake.hasApiKey("stt-remote"))
        assertEquals("", fieldText("stt_key"))
        compose.onNodeWithTag("message").assertExists()
        // 키 값은 어느 읽기·화면에도 없다.
        assertFalse(fake.deviceSettings().toString().contains("CANARY"))
        compose.onNodeWithText("Key: saved", substring = true).assertExists()
        compose.onNodeWithTag("stt_disclosure").assertExists()
        shown = false
        compose.waitForIdle()
        assertFalse("FLAG_SECURE is lifted when the field goes away", secure())
    }

    @Test
    fun aRelayConnectionWaitsForThePersonToConfirmIntegratedProcessing() {
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        assertTrue(secure())
        type("relay_uri", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        click("relay_connect")
        compose.waitForIdle()
        assertEquals("home", fake.pipelineSettings().relay)
        // 연결만으로는 처리 방식을 바꾸지 않는다(D-74: 사람이 확인한다).
        assertNull(fake.setting("pipeline.mode"))
        compose.onNodeWithText("Synced profiles set to integrated processing", substring = true).assertExists()
        click("relay_confirm")
        compose.waitForIdle()
        assertEquals(SettingValue.Text("integrated"), fake.setting("pipeline.mode"))
        compose.onNodeWithTag("pipeline_disclosure").assertExists()
        compose.onNodeWithText("Connecting a new relay switches", substring = true).assertExists()
    }

    @Test
    fun turningIntegratedOffBeforeConfirmingWritesNothing() {
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        type("relay_uri", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        click("relay_connect")
        compose.waitForIdle()
        click("relay_integrated_choice")
        click("relay_confirm")
        compose.waitForIdle()
        assertNull(fake.setting("pipeline.mode"))
    }

    @Test
    fun refusalCodesBecomeSentences() {
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        type("relay_uri", "https://not-a-relay-link")
        click("relay_connect")
        compose.waitForIdle()
        compose.onNodeWithText("Couldn't read the connection link", substring = true).assertExists()
        assertTrue(fake.pipelineSettings().relays.isEmpty())
    }

    @Test
    fun theFirstRunMovesStepsAndRecordsThemWithoutWritingSettings() {
        device.keyboard = false
        val env = env()
        var closed = false
        compose.setContent { OnboardingScreen(fake, env, onClose = { closed = true }, full = true) }
        // 마이크 권한이 이미 있어 그 단계는 없다: DATA, KEYBOARD, PROCESSING, SYNC, TRY.
        compose.onNodeWithTag("onb_progress").assertExists()
        compose.onNodeWithText("1 / 5").assertExists()
        press("onb_next")
        compose.onNodeWithText("2 / 5").assertExists()
        compose.onNodeWithText("It's still off.").assertExists()
        press("onb_skip")
        compose.onNodeWithText("3 / 5").assertExists()
        click("onb_later")
        assertTrue(closed)
        val state = env.onboarding.load()!!
        assertEquals(mapOf(OnboardingStep.DATA to StepRecord.DONE, OnboardingStep.KEYBOARD to StepRecord.SKIPPED), state.records)
        assertFalse(state.completed)
        assertEquals(emptyList<String>(), fake.writes)
    }

    @Test
    fun theLastStepCompletesTheGuide() {
        val env = env()
        var closed = false
        compose.setContent { OnboardingScreen(fake, env, onClose = { closed = true }, full = true) }
        // DATA, PROCESSING, SYNC(선택, D-75 작업 E), TRY. 처리 방식·동기화는 하지 않았으므로 건너뛴다.
        press("onb_next")
        press("onb_skip")
        press("onb_skip")
        compose.onNodeWithText("4 / 4").assertExists()
        type("onb_try_field", "hello")
        compose.onNodeWithTag("onb_try_done").assertExists()
        press("onb_next")
        assertTrue(closed)
        assertTrue(env.onboarding.load()!!.completed)
    }

    /** 첫 실행의 동기화 단계에서 남은 알림·막힘은 그 단계를 떠나면 지운다(「동기화」 화면에 다시 뜨지 않는다). */
    @Test
    fun leavingTheSyncStepForgetsItsNotice() {
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        press("onb_skip")
        env.sync.tasks.notice.value = Notice(listOf(Message(R.string.sync_disconnect_done)), error = false)
        env.sync.tasks.blocked.value = SyncDisconnectView.RelayBlocked(SyncRelayBlock.SECRET, emptyList())
        compose.waitForIdle()
        press("onb_skip")
        compose.waitForIdle()
        assertNull(env.sync.tasks.notice.value)
        assertNull(env.sync.tasks.blocked.value)
    }

    @Test
    fun rotatingTheSyncStepKeepsItsNotice() {
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        press("onb_skip")
        env.sync.tasks.notice.value = Notice(listOf(Message(R.string.sync_disconnect_done)), error = false)
        compose.waitForIdle()
        compose.activityRule.scenario.recreate()
        assertNotNull(env.sync.tasks.notice.value)
    }

    /**
     * 「다음」은 그 단계가 끝났을 때만 간다(키보드 켜짐, 마이크 권한, 처리 방식). 끝나지 않았으면 「건너뛰기」만 가고 그 기록은
     * 건너뜀이다. 시스템 설정에서 돌아오면 다시 읽는다.
     */
    @Test
    fun nextWaitsUntilTheStepIsDone() {
        device.keyboard = false
        device.mic = false
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        compose.onNodeWithText("2 / 6").assertExists()
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        compose.onNodeWithTag("onb_skip").assertExists()
        device.keyboard = true
        resumes.value++
        compose.waitForIdle()
        compose.onNodeWithTag("onb_skip").assertDoesNotExist()
        press("onb_next")
        compose.onNodeWithText("3 / 6").assertExists()
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        device.mic = true
        resumes.value++
        compose.waitForIdle()
        press("onb_next")
        compose.onNodeWithText("4 / 6").assertExists()
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        press("onb_skip")
        compose.onNodeWithText("5 / 6").assertExists()
        // 동기화(선택)도 연결하지 않았으면 「건너뛰기」다.
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        press("onb_skip")
        val records = env.onboarding.load()!!.records
        assertEquals(StepRecord.DONE, records[OnboardingStep.KEYBOARD])
        assertEquals(StepRecord.DONE, records[OnboardingStep.MIC])
        assertEquals(StepRecord.SKIPPED, records[OnboardingStep.PROCESSING])
        assertEquals(StepRecord.SKIPPED, records[OnboardingStep.SYNC])
    }

    /** 처리 방식을 저장하면 그 자리에서 「다음」이 열린다. */
    @Test
    fun savingTheProcessingStepOpensNext() {
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        click("onb_way_direct")
        click("stt_kind_OWN_SERVER")
        type("stt_base_url", "http://100.64.0.10:8080/v1")
        type("stt_model", "whisper-large-v3-turbo")
        click("stt_save")
        compose.waitForIdle()
        compose.onNodeWithTag("onb_next").assertIsEnabled()
    }

    /**
     * 마이크 권한을 물어 허락받으면 그 자리에서 「다음」이 열린다 — 시스템 설정에서 돌아오지 않아도(권한 창은 화면을 떠나지 않을 수
     * 있다). 권한 창은 가짜 결과 등록부가 곧바로 「허락」으로 답한다.
     */
    @Test
    fun grantingTheMicOpensNext() {
        device.mic = false
        val env = env()
        val registry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(
                requestCode: Int,
                contract: ActivityResultContract<I, O>,
                input: I,
                options: ActivityOptionsCompat?,
            ) {
                device.mic = true
                dispatchResult(requestCode, true)
            }
        }
        val owner = object : ActivityResultRegistryOwner {
            override val activityResultRegistry = registry
        }
        compose.setContent {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides owner) {
                OnboardingScreen(fake, env, onClose = {}, full = true)
            }
        }
        press("onb_next")
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        click("onb_mic_ask")
        compose.waitForIdle()
        compose.onNodeWithTag("onb_next").assertIsEnabled()
    }

    /** 동기화 단계에서 연결하면 그 자리에서 「다음」이 열린다. */
    @Test
    fun connectingSyncOpensNext() {
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        press("onb_skip")
        compose.onNodeWithTag("onb_next").assertIsNotEnabled()
        type("sync_input", "https://sync.example.com/invite/abc_123")
        click("sync_connect")
        compose.waitForIdle()
        compose.onNodeWithTag("onb_next").assertIsEnabled()
    }

    /** 단추 줄(이전 · 건너뛰기 · 다음)은 아래에 고정이다 — 긴 단계에서도 내리지 않고 보인다. */
    @Test
    fun theButtonsStayInAFixedBottomBar() {
        val env = env()
        compose.setContent { OnboardingScreen(fake, env, onClose = {}, full = true) }
        press("onb_next")
        click("onb_way_direct")
        compose.onNodeWithTag("onb_skip").assertIsDisplayed()
        compose.onNodeWithTag("onb_next").assertIsDisplayed()
        compose.onNodeWithTag("onb_prev").assertIsDisplayed()
    }

    @Test
    fun historyShowsFixesAndDeletes() {
        val env = env()
        val id = fake.addHistory("final words")
        var open by mutableStateOf<String?>(null)
        compose.setContent {
            val o = open
            if (o == null) HistoryScreen(fake, {}) { open = it } else HistoryItemScreen(fake, env, o) { open = null }
        }
        compose.waitForIdle()
        click("hist_row_$id")
        compose.waitForIdle()
        compose.onNodeWithTag("hist_text").assertExists()
        click("hist_copy")
        assertEquals(listOf("final words"), device.copied)
        click("hist_fix")
        type("hist_edit", " fixed")
        click("hist_save")
        compose.waitForIdle()
        compose.onNodeWithText("Saved the fix.").assertExists()
        assertTrue(fake.historyCorrected(id))
        // 지우기는 확인을 거친다: 「취소」면 그대로, 빨간 「지우기」를 눌러야 지운다.
        click("hist_delete")
        compose.waitForIdle()
        compose.onNodeWithText("Delete this dictation from history? This can't be undone.").assertExists()
        assertConfirmIsAnnounced("hist_delete")
        click("hist_delete_cancel")
        compose.waitForIdle()
        compose.onNodeWithTag("hist_delete_confirm").assertDoesNotExist()
        assertEquals(1, runBlocking { fake.history(10) }.size)
        click("hist_delete")
        click("hist_delete_confirm")
        compose.waitForIdle()
        compose.onNodeWithText("No history yet.").assertExists()
    }

    /**
     * 확인 줄이 떴을 때 화면 읽기가 놓치지 않게: 물음은 정중한 라이브 영역이라 읽히고, 누른 지우기 단추는 사라지지 않고 꺼진 채
     * 남아 초점이 갈 곳을 잃지 않는다.
     */
    private fun assertConfirmIsAnnounced(tag: String) {
        compose.onNodeWithTag("${tag}_question")
            .assert(SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite))
        compose.onNodeWithTag(tag).assertExists().assertIsNotEnabled()
    }

    /** 사전의 용어·치환 규칙 지우기도 확인을 거친다(동기화되므로 다른 기기에서도 지워진다). */
    @Test
    fun removingADictionaryEntryAsksFirst() {
        runBlocking {
            fake.addTerm("talkloft")
            fake.putReplacement(ReplacementInput("깃헙", "GitHub", false, true))
        }
        compose.setContent { DictionaryScreen(fake) {} }
        click("dict_remove_term_talkloft")
        compose.waitForIdle()
        compose.onNodeWithText("Remove this term? The dictionary syncs, so it goes on your other devices too.").assertExists()
        assertConfirmIsAnnounced("dict_remove_term_talkloft")
        assertEquals(listOf("talkloft"), fake.dictionary().terms)
        click("dict_remove_term_talkloft_cancel")
        compose.waitForIdle()
        assertEquals(listOf("talkloft"), fake.dictionary().terms)
        click("dict_remove_term_talkloft")
        click("dict_remove_term_talkloft_confirm")
        compose.waitForIdle()
        assertEquals(emptyList<String>(), fake.dictionary().terms)

        click("dict_remove_rep_깃헙")
        compose.waitForIdle()
        assertEquals(1, fake.dictionary().replacements.size)
        click("dict_remove_rep_깃헙_confirm")
        compose.waitForIdle()
        assertTrue(fake.dictionary().replacements.isEmpty())
    }

    @Test
    fun homeReadinessPointsToTheScreenThatFixesIt() {
        val env = env()
        env.onboarding.save(OnboardingState(OnboardingMode.FULL, completed = true, records = emptyMap()))
        compose.setContent { TalkloftAppContent(fake, env) }
        compose.waitForIdle()
        click("ready_NO_STT")
        compose.onNodeWithText("Speech recognition server").assertExists()
    }

    @Test
    fun aboutShowsTheOnnxRuntimeLicense() {
        val env = env()
        compose.setContent { AboutScreen(env) {} }
        click("about_onnxruntime-LICENSE.txt")
        compose.onNodeWithText("MIT License", substring = true).assertExists()
    }

    @Test
    fun diagnosticsGoToTheShareSheetWithTheRedactedCopy() {
        val env = env()
        compose.setContent { GeneralScreen(fake, env, {}, {}) }
        click("diag_export")
        compose.waitForIdle()
        val report = device.shared.single()
        assertTrue("## settings/config.yaml" in report)
        assertTrue("INFO line" in report)
    }

    @Test
    fun aProfileTakesTargetAppsByPackageOrFromTheLauncherList() {
        val env = env()
        compose.setContent { ProfileScreen(fake, env, "default") {} }
        type("profile_package", "kakao")
        click("profile_add_package")
        compose.onNodeWithText("Not a package name", substring = true).assertExists()
        assertTrue(fake.profiles().single().androidPackages.isEmpty())
        compose.onNodeWithTag("profile_package").performTextClearance()
        type("profile_package", "com.Slack")
        click("profile_add_package")
        compose.waitForIdle()
        click("profile_pick")
        compose.onNodeWithText("KakaoTalk").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf("com.Slack", "com.kakao.talk"), fake.profiles().single().androidPackages)
        click("profile_remove_com.Slack")
        compose.waitForIdle()
        assertEquals(listOf("com.kakao.talk"), fake.profiles().single().androidPackages)
    }

    /**
     * 기본값이 켜짐인 칸은 켤 때 값을 쓰지 않고 키를 지운다(onboarding.md 「프로필」·D-27) — 기본값을 사용자 값으로 굳히는 회귀를
     * 잡는다: `history.enabled`, 프로필 `enabled`, 릴레이 화면의 통합 처리 끄기(`pipeline.mode` 의 기본 `steps`).
     */
    @Test
    fun turningADefaultOnBackRemovesTheKeyInsteadOfWritingTheDefault() {
        val env = env()
        kotlinx.coroutines.runBlocking {
            fake.connectRelay("home", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
            fake.setSetting("pipeline.mode", SettingValue.Text("integrated"))
        }
        var screen by mutableStateOf("history")
        compose.setContent {
            when (screen) {
                "history" -> HistoryScreen(fake, {}) {}
                "profiles" -> ProfilesScreen(fake, {}) {}
                else -> RelayScreen(fake, env) {}
            }
        }
        click("hist_enabled")
        compose.waitForIdle()
        assertEquals(SettingValue.Bool(false), fake.setting("history.enabled"))
        click("hist_enabled")
        compose.waitForIdle()
        assertNull(fake.setting("history.enabled"))

        screen = "profiles"
        compose.waitForIdle()
        click("profile_enabled_default")
        compose.waitForIdle()
        assertEquals(SettingValue.Bool(false), fake.profileSetting("default", "enabled"))
        click("profile_enabled_default")
        compose.waitForIdle()
        assertNull(fake.profileSetting("default", "enabled"))
        assertTrue(fake.profiles().single().enabled)

        screen = "relay"
        compose.waitForIdle()
        click("relay_integrated")
        compose.waitForIdle()
        assertNull(fake.setting("pipeline.mode"))
    }

    @Test
    fun anExperimentalPackIsMarkedAndListedAfterTheStableOne() {
        val env = env()
        compose.setContent { SttScreen(fake, env) {} }
        compose.onNodeWithText("English · experimental").assertExists()
        click("lang_primary_en")
        compose.waitForIdle()
        assertEquals("en", fake.languageSettings().primary)
        assertEquals(emptyList<String>(), fake.languageSettings().mixed)
    }

    /** 13 아래의 앱 언어 고르기는 설정 DB 에 쓰지 않는다 — `ui.language` 도, 동기화·진단 사본도 그것을 모른다(D-75 「언어」). */
    @Test
    fun theAppLanguagePickerNeverTouchesTheSettingsDatabase() {
        val chosen = mutableListOf<AppLanguage>()
        val base = env()
        val env = AppEnv(
            base.device, base.onboarding, base.dataDir, base.facts, base.logLines, base.asset,
            languagePicker = true, setLanguage = { chosen += it }, language = { AppLanguage.SYSTEM },
        )
        compose.setContent { GeneralScreen(fake, env, {}, {}) }
        click("app_language_KO")
        assertEquals(listOf(AppLanguage.KO), chosen)
        assertEquals(emptyList<String>(), fake.writes)
        assertNull(fake.setting("ui.language"))
        assertEquals("system", fake.deviceSettings().uiLanguage)
        click("diag_export")
        compose.waitForIdle()
        assertFalse(AppLocale.PREFS in device.shared.single())
    }

    // ---- 동기화 서버의 릴레이(D-91) ----

    private fun syncedWithRelay() = runBlocking {
        fake.syncConnect("https://sync.example.com/invite/abc")
        fake.syncFirst(FirstSyncMode.MERGE)
        fake.sync.hasRelay = true
    }

    @Test
    fun theRelayScreenOffersToReconnectWhenTheTokenCannotBeSent() {
        syncedWithRelay()
        runBlocking { fake.syncUseRelay("home") }
        fake.relayTokenUnsendable = true
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        compose.waitForIdle()
        click("relay_sync_ask")
        compose.waitForIdle()
        click("relay_sync_use")
        compose.waitForIdle()
        assertFalse(fake.relayTokenUnsendable)
        compose.onNodeWithTag("relay_sync_ask").assertDoesNotExist()
    }

    @Test
    fun aRejectedSyncTokenDoesNotAskForANewLink() {
        syncedWithRelay()
        runBlocking { fake.syncUseRelay("home") }
        fake.relayCheckFailure = TalkloftException.Network("unauthorized")
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        compose.waitForIdle()
        compose.onNodeWithText("disconnect sync and connect again", substring = true).assertExists()
        compose.onNodeWithText("Connect again.", substring = true).assertDoesNotExist()
    }

    @Test
    fun theRelayScreenUsesTheSyncServersRelayOnlyAfterAPress() {
        syncedWithRelay()
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        compose.waitForIdle()
        click("relay_sync_ask")
        compose.waitForIdle()
        compose.onNodeWithText("Sent to the relay sync.example.com", substring = true).assertExists()
        assertTrue(fake.pipelineSettings().relays.isEmpty())
        click("relay_sync_use")
        compose.waitForIdle()
        assertEquals("home", fake.pipelineSettings().relay)
        compose.onNodeWithTag("relay_sync_ask").assertDoesNotExist()
        compose.onNodeWithText("same device token as sync", substring = true).assertExists()
    }

    @Test
    fun aLinkConnectionTellsWhichKeysWereRemoved() {
        fake.relayKeysRemoved = listOf("stt.providers.gw")
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        type("relay_uri", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        click("relay_connect")
        compose.waitForIdle()
        compose.onNodeWithText("stt.providers.gw", substring = true).assertExists()
    }

    @Test
    fun aFailureAfterTheSettingsChangedRefreshesTheScreen() {
        fake.relayLinkFailure = TalkloftException.RelayUnfinished("relay_not_applied", "llm_provider", "gate", listOf("llm.providers.gw"), false)
        val env = env()
        compose.setContent { RelayScreen(fake, env) {} }
        type("relay_uri", "talkloft-relay:1:AbCdEfGh_ijklmnop-0123456789:https://relay.example.ts.net")
        click("relay_connect")
        compose.waitForIdle()
        compose.onNodeWithTag("relay_row_home").assertExists()
        compose.onNodeWithText("Fix the settings error", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Couldn't set up the LLM provider gate", substring = true).assertExists()
        compose.onNodeWithText("llm.providers.gw", substring = true).assertExists()
    }
}
