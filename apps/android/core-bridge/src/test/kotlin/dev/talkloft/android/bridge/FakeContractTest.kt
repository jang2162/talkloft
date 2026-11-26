package dev.talkloft.android.bridge

import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * 파사드 계약의 시나리오 표. 각 시나리오는 [Talkloft] 만 받고, 실제 ffi 의 출처(Rust 파일·함수)를 적는다.
 *
 * 지금은 [FakeTalkloft] 에만 돈다 — JVM 시험에는 libtalkloft_ffi 가 없다. D-72 작업 E 가 호스트용 라이브러리로
 * [RealTalkloft] 를 열 수 있게 되면 같은 [SCENARIOS] 를 임시 데이터 폴더의 실제 파사드에도 돌려 가짜와 맞댄다
 * (android.md 「시험」). 시나리오는 기본 프로필 `default` 하나로 시작하는 새 core 를 전제한다.
 */
class FakeContractTest {

    class Scenario(val name: String, val source: String, val run: suspend (Talkloft) -> Unit)

    companion object {
        private suspend fun expectConfig(code: String, keyPath: String, block: suspend () -> Unit) {
            try {
                block()
            } catch (e: TalkloftException.Config) {
                assertEquals("code", code, e.code)
                assertEquals("keyPath", keyPath, e.keyPath)
                return
            }
            fail("expected Config($code, $keyPath)")
        }

        val SCENARIOS = listOf(
            Scenario("removeTerm of a missing term succeeds", "config settings/edit.rs RemoveTerm (retain)") { t ->
                t.addTerm("Kotlin")
                t.removeTerm("Gradle")
                t.removeTerm("Kotlin")
                assertEquals(emptyList<String>(), t.dictionary().terms)
            },
            Scenario("removeReplacement of a missing pattern succeeds", "config settings/edit.rs RemoveReplacement (retain)") { t ->
                t.removeReplacement("nope")
                assertEquals(0, t.dictionary().replacements.size)
            },
            Scenario("putReplacement replaces the same pattern in place", "config settings/edit.rs put_entry") { t ->
                t.putReplacement(ReplacementInput("a", "1", regex = false, particles = false))
                t.putReplacement(ReplacementInput("b", "2", regex = false, particles = false))
                t.putReplacement(ReplacementInput("a", "3", regex = true, particles = false))
                val r = t.dictionary().replacements
                assertEquals(listOf("a", "b"), r.map { it.pattern })
                assertEquals("3", r[0].to)
                assertTrue(r[0].regex)
            },
            Scenario("setDefaultProfile to a missing id is invalid at default", "config validate.rs default → ffi error.rs invalid") { t ->
                expectConfig("invalid", "default") { t.setDefaultProfile("ghost") }
                assertTrue(t.profiles().single { it.id == "default" }.isDefault)
            },
            Scenario("setDefaultProfile(null) clears the default", "config settings/edit.rs SetDefaultProfile(None)") { t ->
                t.setDefaultProfile(null)
                assertFalse(t.profiles().any { it.isDefault })
            },
            Scenario("removeProfile of a missing id is no_profile", "config settings/edit.rs profile_index") { t ->
                expectConfig("no_profile", "") { t.removeProfile("ghost") }
            },
            Scenario("device desktop-only keys are refused before writing", "ffi core.rs device_key / touches") { t ->
                for (key in listOf("hotkeys", "hotkeys.record.keys", "logging.content_debug_until", "history.keep_recent_audio", "history.keep_audio")) {
                    expectConfig("desktop_only", key) { t.setSetting(key, SettingValue.Bool(true)) }
                    expectConfig("desktop_only", key) { t.removeSetting(key) }
                }
                // 조상도 거절한다: history 나 logging 을 통째로 지우면 그 아래 데스크톱 칸도 바뀐다.
                expectConfig("desktop_only", "history") { t.removeSetting("history") }
                expectConfig("desktop_only", "logging") { t.setSetting("logging", SettingValue.Null) }
                // 형제는 지나간다.
                t.setSetting("history.enabled", SettingValue.Bool(false))
                t.setSetting("stt.language", SettingValue.Text("ko"))
                assertEquals("ko", t.deviceSettings().sttLanguage)
            },
            Scenario("profile desktop-only and content keys are refused", "ffi core.rs profile_key") { t ->
                for (key in listOf("hotkey", "hotkey.keys", "output", "output.mode")) {
                    expectConfig("desktop_only", key) { t.setProfileKey("default", key, SettingValue.Text("x")) }
                    expectConfig("desktop_only", key) { t.removeProfileKey("default", key) }
                }
                for (key in listOf("llm.instructions", "llm")) {
                    expectConfig("content_field", key) { t.setProfileKey("default", key, SettingValue.Text("x")) }
                    expectConfig("content_field", key) { t.removeProfileKey("default", key) }
                }
                t.setProfileKey("default", "llm.style", SettingValue.Text("casual"))
                assertEquals("casual", t.profiles().single().style)
            },
            Scenario("profile key checks run before the profile lookup", "ffi core.rs set_profile_key (profile_key first)") { t ->
                expectConfig("desktop_only", "hotkey") { t.setProfileKey("ghost", "hotkey", SettingValue.Null) }
                expectConfig("no_profile", "") { t.setProfileKey("ghost", "llm.style", SettingValue.Null) }
            },
            Scenario("setApiKey trims and refuses blank values and names", "host secrets.rs set_api_key / checked_name") { t ->
                expectConfig("empty_key", "") { t.setApiKey("anthropic", "   ") }
                expectConfig("empty_key", "") { t.setApiKey("anthropic", "") }
                expectConfig("empty_key_name", "") { t.setApiKey("  ", "sk") }
                t.setApiKey(" anthropic ", "  sk-1  ")
                assertEquals(listOf("anthropic"), t.apiKeys().map { it.name })
                assertTrue(t.deleteApiKey("anthropic ").deleted)
                assertFalse(t.deleteApiKey("anthropic").deleted)
            },
        )
    }

    @Test
    fun fakeMatchesEveryScenario() = runTest {
        val failures = SCENARIOS.mapNotNull { s ->
            try {
                s.run(FakeTalkloft())
                null
            } catch (e: Throwable) {
                "${s.name} [${s.source}]: ${e.message}"
            }
        }
        assertEquals(emptyList<String>(), failures)
    }

    /** 가짜만 가진 것: 키 값을 보관하되 저장 값은 떼어 낸 값이다(실제는 SecretStore 에 trim 한 값을 쓴다). */
    @Test
    fun fakeStoresTheTrimmedKey() = runTest {
        val fake = FakeTalkloft()
        fake.setApiKey("anthropic", "  sk-1  ")
        assertTrue(fake.hasApiKey("anthropic"))
        assertFalse(fake.apiKeys().toString().contains("sk-1"))
    }
}
