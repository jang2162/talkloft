package dev.talkloft.android.ui

import android.content.Context
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.SyncHoldView
import dev.talkloft.ffi.SyncScope
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config
import java.io.File

/**
 * 동기화 화면(D-75 작업 E, Robolectric 위 Compose, 가짜 파사드의 대본 서버): 연결 흐름 ①~④, 흐름을 떠나면 기다림을 풂, 기록 몫은
 * 대가 문장을 읽고 한 번 더 눌러야 켜짐, 연결 코드 QR·복사(민감 칸·`FLAG_SECURE`), 그리고 연결 코드·암호문구가 화면 저장
 * 상태(`rememberSaveable`)에 들어가지 않는 것.
 */
@RunWith(AndroidJUnit4::class)
@Config(qualifiers = "en")
class SyncScreensTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private class Device : DeviceProbe {
        override fun keyboardEnabled() = true
        override fun keyboardSelected() = true
        override fun micGranted() = true
        override fun cameraGranted() = false
        override fun openInputMethodSettings() {}
        override fun showInputMethodPicker() {}
        override fun openAppDetails() {}
        override fun openAppLocaleSettings() = true
        override fun launcherApps() = emptyList<LauncherApp>()
        override fun copySensitive(text: CharSequence) {}
        override fun share(subject: String, text: String) {}
    }

    private val fake = FakeTalkloft()
    private var scheduled = 0
    private var requested = 0
    private val copied = mutableListOf<String>()

    private fun env(): AppEnv {
        val context = compose.activity
        return AppEnv(
            device = Device(),
            onboarding = OnboardingStore(context.getSharedPreferences(OnboardingStore.PREFS, Context.MODE_PRIVATE)),
            dataDir = File(context.cacheDir, "nodata"),
            facts = { DiagnosticsFacts("0.4.0", 4000, "debug", 34, "Test", "ready") },
            logLines = { emptyList() },
            asset = { null },
            sync = SyncHooks(
                ensureSchedule = { scheduled++ },
                copyLinkCode = { copied += it.toString() },
                requestSync = { requested++ },
            ),
        )
    }

    private fun click(tag: String) = compose.onNodeWithTag(tag).performScrollTo().performClick()
    private fun type(tag: String, text: String) = compose.onNodeWithTag(tag).performScrollTo().performTextInput(text)
    private fun text(text: String) = compose.onNodeWithText(text, substring = true).performScrollTo()
    private fun fieldText(tag: String): String =
        compose.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text.orEmpty()
    private fun secure() = compose.activity.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0

    private fun connectedFake() = runBlocking {
        fake.syncConnect("https://sync.example.com/invite/abc")
        fake.syncFirst(FirstSyncMode.MERGE)
    }

    @Test
    fun anInviteWalksScopesRecoveryAndTheFirstSync() {
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        assertTrue("연결 칸이 있는 동안 FLAG_SECURE", secure())
        type("sync_input", "https://sync.example.com/invite/abc_123")
        click("sync_connect")
        compose.waitForIdle()
        // ② 몫: 기록 몫은 꺼져 있고 대가 문장이 보인다.
        compose.onNodeWithTag("sync_switch_history").performScrollTo().assertIsOff()
        compose.onNodeWithTag("sync_switch_profiles").performScrollTo().assertIsOn()
        text("everything you dictate gathers on every connected device").assertExists()
        click("sync_next")
        // ③ 복구 암호문구(초대로 붙은 첫 기기만).
        type("sync_recovery_passphrase", "short")
        text("Use at least 12 characters").assertExists()
        type("sync_recovery_passphrase", " but now long enough")
        click("sync_recovery_save")
        compose.waitForIdle()
        assertEquals(25, fake.sync.lastPassphraseChars)
        // ④ 첫 동기화: 서버가 비어 고를 것이 없다.
        text("The server has no values yet").assertExists()
        click("sync_first")
        compose.waitForIdle()
        compose.onNodeWithTag("sync_server").assertExists()
        assertFalse(fake.syncStatus().firstPending)
        assertTrue("연결 뒤 주기 작업을 맞춘다", scheduled > 0)
        assertEquals(0, requested)
    }

    @Test
    fun aLinkCodeSkipsTheRecoveryStepAndShowsBothChoices() {
        fake.sync.serverRows = 3
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        type("sync_input", "talkloft-sync:1?server=https://sync.example.com&token=abc&key=1.KEY")
        click("sync_connect")
        compose.waitForIdle()
        click("sync_next")
        // ③ 없이 ④ 로: 합치기·바꾸기와 몫마다의 수.
        text("This device has values too").assertExists()
        text("Profiles: 3 from the server").assertExists()
        click("sync_mode_replace")
        text("Dictionary: 3 from the server").assertExists()
        click("sync_first")
        compose.waitForIdle()
        compose.onNodeWithTag("sync_server").assertExists()
        assertEquals(null, fake.sync.lastPassphraseChars)
    }

    @Test
    fun leavingTheFlowReleasesTheWaitAndAsksForASync() {
        val env = env()
        var left = false
        compose.setContent { SyncScreen(fake, env) { left = true } }
        type("sync_input", "https://sync.example.com/invite/abc")
        click("sync_connect")
        compose.waitForIdle()
        assertTrue(fake.syncStatus().firstPending)
        compose.onNodeWithTag("nav_back").performClick()
        assertTrue(left)
        assertFalse(fake.syncStatus().firstPending)
        assertEquals(1, requested)
    }

    @Test
    fun refusalsBecomeSentences() {
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        type("sync_input", "talkloft-sync:garbage")
        click("sync_connect")
        compose.waitForIdle()
        text("Could not read the link code").assertExists()
        assertEquals(null, fake.syncStatus().connection)
    }

    @Test
    fun historySyncNeedsASecondPressAfterTheCostSentence() {
        connectedFake()
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        click("sync_switch_history")
        compose.waitForIdle()
        compose.onNodeWithTag("sync_history_confirm").assertExists()
        assertFalse(fake.syncStatus().scopes.single { it.scope == SyncScope.HISTORY }.enabled)
        click("sync_history_on")
        compose.waitForIdle()
        assertTrue(fake.syncStatus().scopes.single { it.scope == SyncScope.HISTORY }.enabled)
        compose.onNodeWithTag("sync_switch_history").performScrollTo().assertIsOn()
    }

    @Test
    fun heldPartsShowTheirReasonAndMissingPacks() {
        connectedFake()
        fake.sync.held[SyncScope.DICTIONARY] = SyncHoldView.Rejected(messages = emptyList(), missingLanguagePacks = listOf("ja"))
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        text("language pack this device does not have (ja)").assertExists()
        text("On hold: 1").assertExists()
    }

    @Test
    fun theLinkCodeIsDrawnAndCopiedButNeverSavedInScreenState() {
        connectedFake()
        val env = env()
        val registry = SaveableStateRegistry(restoredValues = null) { true }
        compose.setContent {
            CompositionLocalProvider(LocalSaveableStateRegistry provides registry) { SyncScreen(fake, env) {} }
        }
        click("sync_link_create")
        compose.waitForIdle()
        compose.onNodeWithTag("qr_image").assertExists()
        assertTrue("QR 이 보이는 동안 FLAG_SECURE", secure())
        click("sync_link_copy")
        val code = fake.sync.lastLinkCode!!
        assertEquals(listOf(code), copied)
        type("sync_rotate_passphrase", "correct horse battery staple")
        compose.waitForIdle()
        val saved = registry.performSave().toString()
        assertFalse("연결 코드가 저장 상태에 없다", saved.contains("FAKELINKTOKEN"))
        assertFalse("암호문구가 저장 상태에 없다", saved.contains("battery"))
        // 숨기면 화면에서도 사라진다.
        click("sync_link_hide")
        compose.waitForIdle()
        compose.onNodeWithTag("qr_image").assertDoesNotExist()
    }

    @Test
    fun disconnectingAsksTwiceAndReschedules() {
        connectedFake()
        val env = env()
        compose.setContent { SyncScreen(fake, env) {} }
        click("sync_disconnect")
        click("sync_disconnect_no")
        assertTrue(fake.sync.connected)
        click("sync_disconnect")
        click("sync_disconnect_yes")
        compose.waitForIdle()
        assertFalse(fake.sync.connected)
        compose.onNodeWithTag("sync_connect").assertExists()
        assertTrue(scheduled > 0)
    }
}
