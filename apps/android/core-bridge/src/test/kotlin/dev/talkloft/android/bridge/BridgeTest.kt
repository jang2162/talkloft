package dev.talkloft.android.bridge

import dev.talkloft.ffi.HostInfo
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.LogLevel
import dev.talkloft.ffi.SecretStore
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeFalse
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class BridgeTest {
    @get:Rule val tmp = TemporaryFolder()

    @Test
    fun pathsLiveUnderTheNoBackupRoot() {
        val paths = TalkloftPaths(File("/nb"))
        assertEquals(File("/nb/talkloft/data"), paths.dataDir)
        assertEquals(File("/nb/talkloft/secrets"), paths.secretsDir)
    }

    @Test
    fun deviceNamePrefersTheUserNameThenModel() {
        assertEquals("내 폰", AndroidHostInfo.pickDeviceName(" 내 폰 ", "Pixel 9"))
        assertEquals("Pixel 9", AndroidHostInfo.pickDeviceName("  ", "Pixel 9"))
        assertEquals("Android", AndroidHostInfo.pickDeviceName(null, null))
    }

    /**
     * 기본 JVM 시험에는 libtalkloft_ffi 가 없다. 열기가 예외로 앱을 죽이지 않고 「core 없음」이 돼야 한다.
     * 호스트 ffi 로 돌릴 때(-Ptalkloft.hostFfiDir)는 라이브러리가 있으므로 건너뛴다 — 그때는 RealFfiTest 가 연다.
     */
    @Test
    fun openWithoutNativeLibraryIsUnavailable() = runTest {
        assumeFalse("the host ffi library is on jna.library.path", HostFfi.required)
        val noSecrets = object : SecretStore {
            override fun get(name: String): String? = null
            override fun set(name: String, value: String) = Unit
            override fun delete(name: String) = false
        }
        val host = object : HostInfo {
            override fun deviceName() = "test"
            override fun platformName() = AndroidHostInfo.PLATFORM
        }
        val result = TalkloftLoader.open(
            dataDir = File(tmp.root, "data"),
            secretStore = noSecrets,
            hostInfo = host,
            logSink = RingLogSink(LogRing(), { _, _, _ -> }),
            maxLevel = LogLevel.INFO,
        )
        assertEquals(OpenResult.Unavailable(TalkloftLoader.CODE_NO_LIBRARY), result)
    }

    @Test
    fun aFailingNativePreparationIsPlatformTlsAndSkipsOpening() = runTest {
        var opened = false
        val result = TalkloftLoader.open(
            dataDir = File(tmp.root, "data"),
            secretStore = object : SecretStore {
                override fun get(name: String): String? = null.also { opened = true }
                override fun set(name: String, value: String) = Unit
                override fun delete(name: String) = false
            },
            hostInfo = object : HostInfo {
                override fun deviceName() = "test".also { opened = true }
                override fun platformName() = AndroidHostInfo.PLATFORM
            },
            // 로그 출구는 프로세스에 한 번만 걸린다. 호스트 ffi 로 돌 때 이 시험이 먼저 돌아도 RealFfiTest 의 출구가 걸리게 한다.
            logSink = RealFfiTest.TestLog,
            maxLevel = LogLevel.DEBUG,
            prepareNative = { throw RuntimeException("jni failure") },
        )
        if (HostFfi.required) {
            assertEquals(OpenResult.Unavailable(TalkloftLoader.CODE_PLATFORM_TLS), result)
        } else {
            // 호스트 ffi 가 없으면 로그 출구를 거는 첫 단계에서 라이브러리를 못 읽는다 — 준비보다 먼저다.
            assertEquals(OpenResult.Unavailable(TalkloftLoader.CODE_NO_LIBRARY), result)
        }
        assertFalse("openCore must not run", opened)
        assertFalse(File(tmp.root, "data").exists())
    }

    @Test
    fun errorKindsAndCodesComeFromTheVariant() {
        assertEquals("config" to "no_profile", kc(TalkloftException.Config("no_profile", "profiles[0]")))
        assertEquals("storage" to "settings_corrupt", kc(TalkloftException.Storage("settings_corrupt")))
        assertEquals("auth" to "auth", kc(TalkloftException.Auth("keychain:anthropic")))
        assertEquals("internal" to "panic", kc(TalkloftException.Internal("panic")))
    }

    private fun kc(e: TalkloftException) = TalkloftLoader.kindOf(e) to TalkloftLoader.codeOf(e)

    @Test
    fun fakeFacadeKeepsKeyValuesOutOfReadsAndFailsOnce() = runTest {
        val fake = FakeTalkloft()
        fake.setApiKey("anthropic", "sk-secret")
        val keys = fake.apiKeys()
        assertEquals(KeyState.PRESENT, keys.single { it.name == "anthropic" }.state)
        assertFalse(keys.toString().contains("sk-secret"))

        fake.failNext = TalkloftException.Config("invalid", "stt.language")
        try {
            fake.addTerm("Kotlin")
            fail("expected failure")
        } catch (e: TalkloftException.Config) {
            assertEquals("invalid", e.code)
        }
        fake.addTerm("Kotlin")
        assertEquals(listOf("Kotlin"), fake.dictionary().terms)
        assertEquals(listOf("setApiKey", "addTerm"), fake.writes)

        fake.addProfile("chat", "메신저")
        fake.setDefaultProfile("chat")
        assertTrue(fake.profiles().single { it.id == "chat" }.isDefault)
        assertFalse(fake.profiles().single { it.id == "default" }.isDefault)
    }
}
