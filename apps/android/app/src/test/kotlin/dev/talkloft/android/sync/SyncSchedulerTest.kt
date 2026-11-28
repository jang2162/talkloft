package dev.talkloft.android.sync

import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SyncTrigger
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 동기화를 부르는 때의 앱 몫(D-75 작업 E): 변경 5초 뒤 한 번(디바운스), 부른 뒤 주기 작업을 연결 상태에 맞춤, 동기화 몫의 쓰기만
 * 알림, 연결 코드 클립보드 지우기. 서버에 물을지의 판정 자체는 Rust(`sync_on`)와 [FakeTalkloft] 의 계약 시험이 본다.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SyncSchedulerTest {
    private val fake = FakeTalkloft()
    private val ensured = mutableListOf<Boolean>()
    private val logged = mutableListOf<String>()

    private fun TestScope.scheduler() = SyncScheduler(this, { fake }, { ensured += it }, { logged += it })

    private suspend fun connected() {
        fake.syncConnect("https://sync.example.com/invite/abc")
        fake.syncFirst(FirstSyncMode.MERGE)
    }

    @Test
    fun aBurstOfChangesSyncsOnceFiveSecondsAfterTheLast() = runTest {
        connected()
        val scheduler = scheduler()
        val notifying = SyncNotifyingTalkloft(fake, scheduler::changed)
        val before = fake.sync.serverCalls
        notifying.addTerm("Kotlin")
        advanceTimeBy(3_000)
        notifying.addTerm("Gradle")
        advanceTimeBy(4_999)
        runCurrent()
        assertEquals("아직 5초가 지나지 않았다", before, fake.sync.serverCalls)
        advanceTimeBy(2)
        runCurrent()
        assertEquals(before + 1, fake.sync.serverCalls)
        assertEquals(0u, fake.syncStatus().pending)
        assertEquals(listOf(true), ensured)
    }

    @Test
    fun onlyWritesToSyncedPartsAreAnnounced() = runTest {
        var changes = 0
        val notifying = SyncNotifyingTalkloft(fake) { changes++ }
        notifying.setSetting("stt.language", SettingValue.Text("ko"))
        notifying.setApiKey("anthropic", "sk-1")
        assertEquals("기기 설정·API 키는 동기화하지 않는다", 0, changes)
        notifying.addTerm("Kotlin")
        notifying.putReplacement(dev.talkloft.ffi.ReplacementInput("a", "b", regex = false, particles = false))
        notifying.addProfile("work", null)
        notifying.setDictationLanguage("ko", listOf("en"))
        notifying.reportInsert("01JD0000000000000000000000", InsertResult.INSERTED)
        assertEquals(5, changes)
        // 실패한 쓰기는 알리지 않는다.
        fake.failNext = TalkloftException.Config("invalid", "")
        runCatching { notifying.addTerm("x") }
        assertEquals(5, changes)
    }

    @Test
    fun aTriggerReschedulesTheBackgroundWorkFromTheConnection() = runTest {
        val scheduler = scheduler()
        assertFalse("연결하지 않았으면 서버에 묻지 않는다", scheduler.run(SyncTrigger.PERIODIC))
        assertEquals(listOf(false), ensured)
        connected()
        assertTrue(scheduler.run(SyncTrigger.SETTINGS_OPENED))
        assertEquals(listOf(false, true), ensured)
        // 실패는 종류 코드만 남긴다.
        fake.sync.failWith = "unreachable"
        assertTrue(scheduler.run(SyncTrigger.PERIODIC))
        assertEquals(listOf("sync periodic failed: unreachable"), logged)
        // 다른 데서 끊긴 연결이면 주기 작업을 지운다.
        fake.syncDisconnect()
        scheduler.run(SyncTrigger.KEYBOARD)
        assertEquals(false, ensured.last())
    }

    @Test
    fun theFlowWaitStopsEveryTrigger() = runTest {
        fake.syncConnect("https://sync.example.com/invite/abc")
        val scheduler = scheduler()
        for (t in SyncTrigger.entries) assertFalse(t.name, scheduler.run(t))
        assertTrue(fake.syncLeaveFlow())
        assertTrue(scheduler.run(SyncTrigger.SETTINGS_OPENED))
    }
}
