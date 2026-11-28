package dev.talkloft.android.bridge

import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.KeySource
import dev.talkloft.ffi.ProfileChoiceSource
import dev.talkloft.ffi.KeyState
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
 * 여기서는 [FakeTalkloft] 에 돌고, [RealFfiTest.realMatchesEveryScenario] 가 같은 [SCENARIOS] 를 임시 데이터 폴더의
 * 실제 파사드(호스트용 libtalkloft_ffi, -Ptalkloft.hostFfiDir)에 돌려 맞댄다(android.md 「시험」). 시나리오는 새 core 하나를
 * 받되 처음 데이터(기본 프로필 ID, 기본 사전)에 기대지 않는다 — 가짜와 실제의 처음 데이터가 다르다.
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

        /** 지금의 기본 프로필 ID. 가짜는 `default`, 실제 새 core 는 `messenger` 다 — 시나리오는 어느 쪽에도 기대지 않는다. */
        private fun defaultProfile(t: Talkloft): String = t.profiles().single { it.isDefault }.id

        val SCENARIOS = listOf(
            Scenario("removeTerm of a missing term succeeds", "config settings/edit.rs RemoveTerm (retain)") { t ->
                val before = t.dictionary().terms
                assertFalse("Gradle" in before || "Kotlin" in before)
                t.addTerm("Kotlin")
                assertEquals(before + "Kotlin", t.dictionary().terms)
                t.removeTerm("Gradle")
                t.removeTerm("Kotlin")
                assertEquals(before, t.dictionary().terms)
            },
            Scenario("removeReplacement of a missing pattern succeeds", "config settings/edit.rs RemoveReplacement (retain)") { t ->
                val before = t.dictionary().replacements
                t.removeReplacement("nope")
                assertEquals(before, t.dictionary().replacements)
            },
            Scenario("putReplacement replaces the same pattern in place", "config settings/edit.rs put_entry") { t ->
                val before = t.dictionary().replacements.map { it.pattern }
                t.putReplacement(ReplacementInput("a", "1", regex = false, particles = false))
                t.putReplacement(ReplacementInput("b", "2", regex = false, particles = false))
                t.putReplacement(ReplacementInput("a", "3", regex = true, particles = false))
                val r = t.dictionary().replacements
                assertEquals(before + listOf("a", "b"), r.map { it.pattern })
                val a = r.single { it.pattern == "a" }
                assertEquals("3", a.to)
                assertTrue(a.regex)
            },
            Scenario("setDefaultProfile to a missing id is invalid at default", "config validate.rs default → ffi error.rs invalid") { t ->
                val before = defaultProfile(t)
                expectConfig("invalid", "default") { t.setDefaultProfile("ghost") }
                assertEquals(before, defaultProfile(t))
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
                val id = defaultProfile(t)
                for (key in listOf("hotkey", "hotkey.keys", "output", "output.mode")) {
                    expectConfig("desktop_only", key) { t.setProfileKey(id, key, SettingValue.Text("x")) }
                    expectConfig("desktop_only", key) { t.removeProfileKey(id, key) }
                }
                for (key in listOf("llm.instructions", "llm")) {
                    expectConfig("content_field", key) { t.setProfileKey(id, key, SettingValue.Text("x")) }
                    expectConfig("content_field", key) { t.removeProfileKey(id, key) }
                }
                t.setProfileKey(id, "llm.style", SettingValue.Text("casual"))
                assertEquals("casual", t.profiles().single { it.id == id }.style)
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
                assertEquals(KeyState.PRESENT, t.apiKeys().single { it.name == "anthropic" }.state)
                assertTrue(t.deleteApiKey("anthropic ").deleted)
                assertFalse(t.deleteApiKey("anthropic").deleted)
            },
            Scenario("apiKeys lists the referenced keys with their state", "ffi views.rs api_keys") { t ->
                // Android 기본 설정의 LLM 제공자 둘이 참조하는 키. 넣기 전에도 「없음」으로 보인다.
                val first = t.apiKeys()
                assertEquals(listOf("anthropic", "openai"), first.map { it.name })
                assertEquals(listOf(listOf("anthropic-fast"), listOf("openai-fast")), first.map { it.providers })
                assertTrue(first.all { it.state == KeyState.MISSING && it.source == KeySource.KEYCHAIN })
                t.setApiKey("anthropic", "sk-1")
                assertEquals(
                    listOf(KeyState.PRESENT, KeyState.MISSING),
                    t.apiKeys().map { it.state },
                )
                // 참조되지 않은 이름에 넣은 키는 목록에 나오지 않는다.
                t.setApiKey("unreferenced", "sk-2")
                assertEquals(listOf("anthropic", "openai"), t.apiKeys().map { it.name })
                assertTrue(t.deleteApiKey("anthropic").deleted)
                assertEquals(KeyState.MISSING, t.apiKeys().single { it.name == "anthropic" }.state)
            },
            // --- 받아쓰기 세션(D-75 작업 B) ---
            Scenario("startDictation on a new core is no_stt", "ffi session.rs start (remote_stt_chain → no_stt)") { t ->
                try {
                    t.startDictation(DictationRequest(appPackage = "org.example.chat"), NoListener)
                    fail("expected NotReady(no_stt)")
                } catch (e: TalkloftException.NotReady) {
                    assertEquals("no_stt", e.reason)
                }
            },
            Scenario("reportInsert of an unknown utterance is false, a non-ULID is utterance_id", "ffi core.rs report_insert / session.rs report_insert") { t ->
                assertFalse(t.reportInsert("01HZZZZZZZZZZZZZZZZZZZZZZZ", InsertResult.INSERTED))
                assertFalse(t.reportInsert("01HZZZZZZZZZZZZZZZZZZZZZZZ", InsertResult.FAILED))
                try {
                    t.reportInsert("not-a-ulid", InsertResult.INSERTED)
                    fail("expected Internal(utterance_id)")
                } catch (e: TalkloftException.Internal) {
                    assertEquals("utterance_id", e.code)
                }
            },
            Scenario("chooseProfile: chip, then package (case-sensitive), then default", "ffi session.rs choose / core profile.rs ProfileMatcher (Android)") { t ->
                t.addProfile("kb_notes", "Notes")
                t.setProfileKey("kb_notes", "match.android_package", SettingValue.TextList(listOf("org.example.kbnotes")))
                t.addProfile("kb_titled", null)
                t.setProfileKey("kb_titled", "match.android_package", SettingValue.TextList(listOf("org.example.kbtitled")))
                t.setProfileKey("kb_titled", "match.window_title", SettingValue.TextList(listOf("(?i)notes")))
                val default = defaultProfile(t)
                assertEquals("kb_notes" to ProfileChoiceSource.APP_MATCH, t.chooseProfile("org.example.kbnotes", null)?.pair())
                assertEquals(default to ProfileChoiceSource.DEFAULT, t.chooseProfile("org.example.KBNOTES", null)?.pair())
                // 창 제목 조건이 있으면 Android 에서 맞지 않는다.
                assertEquals(default to ProfileChoiceSource.DEFAULT, t.chooseProfile("org.example.kbtitled", null)?.pair())
                assertEquals("kb_titled" to ProfileChoiceSource.CHIP, t.chooseProfile("org.example.kbnotes", "kb_titled")?.pair())
                // 없는 칩·꺼진 프로필은 앱 매칭으로 넘어간다.
                assertEquals("kb_notes" to ProfileChoiceSource.APP_MATCH, t.chooseProfile("org.example.kbnotes", "ghost")?.pair())
                t.setProfileKey("kb_titled", "enabled", SettingValue.Bool(false))
                assertEquals("kb_notes" to ProfileChoiceSource.APP_MATCH, t.chooseProfile("org.example.kbnotes", "kb_titled")?.pair())
                t.setProfileKey("kb_notes", "enabled", SettingValue.Bool(false))
                assertEquals(default to ProfileChoiceSource.DEFAULT, t.chooseProfile("org.example.kbnotes", null)?.pair())
                t.setDefaultProfile(null)
                assertEquals(null, t.chooseProfile(null, null))
            },
            // --- 미리보기 띠(D-75 작업 C) ---
            Scenario("previewDraft splits sentences and toggles only revertible segments", "ffi preview.rs PreviewDraft / core preview.rs segments") { t ->
                t.previewDraft(FakeDictatedText("같은 문장. 바뀐 문장이야."), FakeDictatedText("같은 문장. 바뀐 문장이에요.")).use { d ->
                    val s = d.segments()
                    assertEquals(listOf("같은 문장.", "바뀐 문장이야."), s.map { it.text.expose() })
                    assertEquals(listOf("같은 문장.", "바뀐 문장이에요."), s.map { it.original.expose() })
                    assertEquals(listOf(false, true), s.map { it.revertible })
                    assertFalse(d.toggle(0))
                    assertFalse(d.toggle(2))
                    assertFalse(d.toggle(-1))
                    assertTrue(d.toggle(1))
                    assertTrue(d.segments()[1].reverted)
                    assertEquals("같은 문장. 바뀐 문장이에요.", d.text().expose())
                    assertEquals(1, d.editCount())
                    assertTrue(d.toggle(1))
                    assertEquals("같은 문장. 바뀐 문장이야.", d.text().expose())
                    assertEquals(0, d.editCount())
                    assertFalse(d.toString().contains("문장"))
                    assertFalse(s.toString().contains("문장"))
                }
            },
            Scenario("reportPreview of an unknown utterance is false, a non-ULID is utterance_id", "ffi core.rs report_preview / preview.rs report") { t ->
                t.previewDraft(FakeDictatedText("하나."), FakeDictatedText("하나")).use { d ->
                    for (r in PreviewResult.entries) {
                        assertFalse(t.reportPreview("01HZZZZZZZZZZZZZZZZZZZZZZZ", d, r, 10))
                    }
                    try {
                        t.reportPreview("not-a-ulid", d, PreviewResult.INSERTED, 0)
                        fail("expected Internal(utterance_id)")
                    } catch (e: TalkloftException.Internal) {
                        assertEquals("utterance_id", e.code)
                    }
                }
            },
            Scenario("needsLeadingSpace follows the host rule", "host dictation.rs needs_leading_space") { t ->
                val cases = listOf(
                    Triple("hello", "world", true),
                    Triple("안녕", "하세요", true),
                    Triple("v2", "릴리스", true),
                    Triple("hello ", "world", false),
                    Triple("끝.", "다음", false),
                    Triple("줄\n", "다음", false),
                    Triple("hello", " world", false),
                    Triple("hello", ", world", false),
                    Triple("안녕", "。다음", false),
                    Triple("안녕", "「인용」", false),
                    Triple("안녕", "！", false),
                    Triple("", "world", false),
                    Triple("hello", "", false),
                )
                for ((before, text, expected) in cases) {
                    assertEquals("$before|$text", expected, t.needsLeadingSpace(before, FakeDictatedText(text)))
                }
                assertFalse(t.needsLeadingSpace(null, FakeDictatedText("world")))
            },
        )

        private fun dev.talkloft.ffi.ProfileChoiceView.pair() = profileId to source

        object NoListener : DictationListener {
            override fun onState(state: dev.talkloft.ffi.SessionState) {}
            override fun onChunkTranscribed(transcribed: Int) {}
            override fun onLevel(level: Float) {}
        }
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
