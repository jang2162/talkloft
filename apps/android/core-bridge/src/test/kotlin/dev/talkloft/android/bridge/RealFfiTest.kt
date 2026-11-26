package dev.talkloft.android.bridge

import dev.talkloft.ffi.HostInfo
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.LogLevel
import dev.talkloft.ffi.LogSink
import dev.talkloft.ffi.LogSinkException
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SecretStore
import dev.talkloft.ffi.SecretStoreException
import dev.talkloft.ffi.SensitiveText
import dev.talkloft.ffi.TalkloftException
import dev.talkloft.ffi.ffiVersion
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.cancellation.CancellationException

/**
 * 생성 바인딩으로 호스트용 실제 ffi(`libtalkloft_ffi.dylib`/`.so`)를 JVM 에서 부른다(D-72 사용자 결정 5, ffi.md 「시험」).
 *
 * Rust 시험으로는 보이지 않는 자리 — UniFFI 가 나르는 한국어 UTF-8·빈 글·긴 글, 오류 갈래, 비동기 취소, 콜백에서 던진
 * Kotlin 예외, 객체 수명 — 와, 가짜 파사드와 같은 시나리오 표([FakeContractTest.SCENARIOS])를 실제 파사드에 돌려 맞댄다.
 *
 * `-Ptalkloft.hostFfiDir=<폴더>` 로 돌릴 때만 돈다(core-bridge/build.gradle.kts). 주지 않으면 건너뛴다 — CI 의
 * `ffi-bindings` 잡이 호스트 라이브러리를 빌드하고 이 속성으로 돌린다. 키체인·네트워크·실제 데이터 폴더를 쓰지 않는다.
 */
class RealFfiTest {
    @get:Rule val tmp = TemporaryFolder()

    @Before
    fun needsHostLibrary() {
        assumeTrue("needs -Ptalkloft.hostFfiDir (host libtalkloft_ffi)", HostFfi.required)
    }

    @Test
    fun realMatchesEveryScenario() = runBlocking {
        val failures = FakeContractTest.SCENARIOS.mapNotNull { s ->
            open().use { t ->
                try {
                    s.run(t)
                    null
                } catch (e: Throwable) {
                    "${s.name} [${s.source}]: $e"
                }
            }
        }
        assertEquals(emptyList<String>(), failures)
    }

    @Test
    fun koreanEmojiAndCombiningMarksCrossUnchanged() = runBlocking {
        open().use { t ->
            // 완성형, 이모지(서로게이트 쌍 + 결합 문자), 분해형(e + U+0301), 한자, 제어 문자 아닌 공백(U+00A0)
            val term = "받아쓰기 용어 🎙️ é 漢字 끝"
            val before = t.dictionary().terms
            t.addTerm(term)
            assertEquals(before + term, t.dictionary().terms)

            t.addProfile("work", "업무 ✍️ 프로필")
            assertEquals("업무 ✍️ 프로필", t.profiles().single { it.id == "work" }.name)

            t.putReplacement(ReplacementInput("코틀린", "Kotlin", regex = false, particles = true))
            val r = t.dictionary().replacements.single { it.pattern == "코틀린" }
            assertEquals("Kotlin", r.to)
            assertTrue(r.particles)
        }
    }

    @Test
    fun longTextCrossesBothWays() = runBlocking {
        open().use { t ->
            val long = "가나다라마바사🎙️".repeat(20_000) // 160,000 스칼라 값, UTF-8 로 약 0.5 MB
            t.putReplacement(ReplacementInput("long", long, regex = false, particles = false))
            assertEquals(long, t.dictionary().replacements.single { it.pattern == "long" }.to)
        }
        SensitiveText("한".repeat(1_000_000)).use { s ->
            assertEquals(1_000_000u, s.charLen())
            assertEquals(1_000_000, s.expose().length)
        }
    }

    @Test
    fun sensitiveTextRoundTripsAndHidesItsContent() {
        SensitiveText("안녕하세요 UniFFI 🎙️").use { s ->
            assertEquals("안녕하세요 UniFFI 🎙️", s.expose())
            // 유니코드 스칼라 값 수(🎙️ 는 U+1F399 + U+FE0F 둘) — Kotlin String.length(UTF-16 단위, 16)와 다르다.
            assertEquals(15u, s.charLen())
            assertEquals(16, s.expose().length)
            assertFalse(s.isEmpty())
            assertFalse(s.toString().contains("안녕"))
        }
        SensitiveText("").use { s ->
            assertEquals("", s.expose())
            assertEquals(0u, s.charLen())
            assertTrue(s.isEmpty())
        }
    }

    @Test
    fun emptyStringsAreRefusedWithCodesNotMessages() = runBlocking {
        open().use { t ->
            try {
                t.setApiKey("", "")
                fail("expected Config")
            } catch (e: TalkloftException.Config) {
                assertEquals("empty_key_name", e.code)
            }
        }
    }

    @Test
    fun storageErrorsArriveAsTheStorageVariant() = runBlocking {
        val dataDir = File(tmp.root, "broken").apply { mkdirs() }
        File(dataDir, "settings.db").writeText("this is not sqlite")
        when (val r = TalkloftLoader.open(dataDir, MemorySecrets(), TestHost, TestLog, LogLevel.DEBUG)) {
            is OpenResult.Failed -> assertEquals("storage" to "settings_corrupt", r.kind to r.code)
            else -> fail("expected storage failure, got $r")
        }
    }

    @Test
    fun aFailingSecretStoreIsUnreadableAndAuth() = runBlocking {
        val secrets = MemorySecrets()
        open(secrets).use { t ->
            secrets.failing = true
            assertEquals(KeyState.UNREADABLE, t.apiKeys().single { it.name == "anthropic" }.state)
            try {
                t.setApiKey("anthropic", CANARY)
                fail("expected Auth")
            } catch (e: TalkloftException.Auth) {
                assertEquals("keychain:anthropic", e.reference)
                assertFalse("$e ${e.message}".contains(CANARY))
            }
        }
    }

    @Test
    fun apiKeyValuesReachTheStoreButNotLogsOrReads() = runBlocking {
        val secrets = MemorySecrets()
        TestLog.lines.clear()
        open(secrets).use { t ->
            t.setApiKey("anthropic", "  $CANARY  ")
            assertEquals(CANARY, secrets.values["anthropic"])
            val keys = t.apiKeys()
            assertEquals(KeyState.PRESENT, keys.single { it.name == "anthropic" }.state)
            assertFalse(keys.toString().contains(CANARY))
        }
        assertTrue("expected some Rust log lines", TestLog.lines.isNotEmpty())
        assertFalse(TestLog.lines.any { it.contains(CANARY) })
    }

    /** 콜백이 Kotlin 예외를 던져도 Rust 가 패닉하지 않는다(ffi.md 「로그」, 작업 B 사소 4 의 Kotlin 쪽 실증). */
    @Test
    fun aThrowingLogSinkDropsLinesWithoutBreakingCalls() = runBlocking {
        TestLog.throwing = true
        val thrownBefore = TestLog.thrown.get()
        try {
            open().use { t ->
                t.addTerm("로그 실패 중")
                assertTrue("로그 실패 중" in t.dictionary().terms)
            }
        } finally {
            TestLog.throwing = false
        }
        assertTrue("the sink was called and threw", TestLog.thrown.get() > thrownBefore)
        TestLog.lines.clear()
        open().use { it.deviceId() }
        assertTrue("lines flow again after the sink recovers", TestLog.lines.any { it.startsWith("talkloft_ffi") })
    }

    /**
     * Kotlin 코루틴을 취소하면 Rust 퓨처를 기다리지 않고 돌아오고(D-72 「확인할 것」), 그 core 는 그 뒤에도 쓸 수 있다.
     * `api_keys` 는 `spawn_blocking` 에서 `SecretStore.get` 을 부르므로, 그 콜백을 붙잡아 둔 채로 취소한다.
     */
    @Test
    fun cancellingACoroutineReturnsWithoutWaitingForRust() = runBlocking {
        val secrets = MemorySecrets()
        open(secrets).use { t ->
            val entered = CountDownLatch(1)
            val release = CountDownLatch(1)
            secrets.onGet = {
                entered.countDown()
                release.await(10, TimeUnit.SECONDS)
            }
            try {
                val call = async(Dispatchers.Default, start = CoroutineStart.UNDISPATCHED) { t.apiKeys() }
                assertTrue("SecretStore.get was reached", entered.await(10, TimeUnit.SECONDS))
                call.cancel()
                val outcome = withTimeoutOrNull(5_000) {
                    try {
                        call.await()
                        "completed"
                    } catch (_: CancellationException) {
                        "cancelled"
                    }
                }
                assertEquals("cancelled", outcome)
            } finally {
                secrets.onGet = null
                release.countDown()
            }
            withTimeout(10_000) { assertTrue(t.apiKeys().isNotEmpty()) }
        }
    }

    @Test
    fun theLibraryIsTheWorkspaceVersion() {
        val cargo = File(HostFfi.repoRoot, "Cargo.toml").readLines()
        val pkg = cargo.indexOfFirst { it.trim() == "[workspace.package]" }
        val version = cargo.drop(pkg + 1).first { it.trim().startsWith("version") }.substringAfter('"').substringBefore('"')
        assertEquals(version, ffiVersion())
    }

    @Test
    fun closedObjectsRefuseFurtherCalls() = runBlocking {
        val t = open()
        t.close()
        try {
            t.deviceId()
            fail("expected IllegalStateException after close")
        } catch (_: IllegalStateException) {
        }
    }

    private suspend fun open(secrets: SecretStore = MemorySecrets()): Talkloft {
        val dir = tmp.newFolder()
        return when (val r = TalkloftLoader.open(File(dir, "data"), secrets, TestHost, TestLog, LogLevel.DEBUG)) {
            is OpenResult.Opened -> r.talkloft
            else -> throw AssertionError("could not open the real core: $r")
        }
    }

    class MemorySecrets : SecretStore {
        val values = ConcurrentHashMap<String, String>()
        @Volatile var failing = false
        @Volatile var onGet: (() -> Unit)? = null

        override fun get(name: String): String? {
            onGet?.invoke()
            if (failing) throw SecretStoreException.Failed("test_failure")
            return values[name]
        }

        override fun set(name: String, value: String) {
            if (failing) throw SecretStoreException.Failed("test_failure")
            values[name] = value
        }

        override fun delete(name: String): Boolean {
            if (failing) throw SecretStoreException.Failed("test_failure")
            return values.remove(name) != null
        }
    }

    object TestHost : HostInfo {
        override fun deviceName() = "JVM 시험 기기"
        override fun platformName() = "jvm-test"
    }

    /** 프로세스에 하나뿐인 로그 출구(두 번째 설치는 `log_sink_installed`). 이 파일의 시험이 모두 이것을 넘긴다. */
    object TestLog : LogSink {
        val lines = CopyOnWriteArrayList<String>()
        val thrown = AtomicInteger()
        @Volatile var throwing = false

        override fun log(level: LogLevel, target: String, message: String) {
            if (throwing) {
                thrown.incrementAndGet()
                throw LogSinkException.Failed()
            }
            lines += "$target $message"
        }
    }

    companion object {
        private const val CANARY = "sk-CANARY-7f3a"
    }
}

/** 호스트 ffi 시험을 돌리는가(core-bridge/build.gradle.kts 가 `talkloft.hostFfi=required` 를 준다). */
object HostFfi {
    val required: Boolean = System.getProperty("talkloft.hostFfi") == "required"

    /** 저장소 루트(core-bridge/build.gradle.kts 가 `talkloft.repoRoot` 로 준다). */
    val repoRoot: File = File(System.getProperty("talkloft.repoRoot") ?: error("talkloft.repoRoot is not set"))
}
