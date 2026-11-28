package dev.talkloft.android.sync

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.work.ListenableWorker
import androidx.work.NetworkType
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.testing.TestListenableWorkerBuilder
import androidx.work.testing.WorkManagerTestInitHelper
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.TimeUnit

/** WorkManager 주기 작업(D-72 사용자 결정 4): 15분, 「네트워크 연결됨」, 하나만, 끊으면 지움. 작업은 실패해도 성공으로 끝난다. */
@RunWith(AndroidJUnit4::class)
class SyncWorkerTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Before
    fun testWorkManager() {
        WorkManagerTestInitHelper.initializeTestWorkManager(context)
    }

    private fun infos(): List<WorkInfo> = WorkManager.getInstance(context).getWorkInfosForUniqueWork(SyncWorker.NAME).get()

    @Test
    fun connectedSchedulesOnePeriodicWorkOnTheNetworkAndDisconnectedRemovesIt() {
        val background = WorkManagerBackgroundSync(context)
        background.ensure(true)
        background.ensure(true)
        val live = infos().filter { !it.state.isFinished }
        assertEquals("하나만 둔다(KEEP)", 1, live.size)
        val info = live.single()
        assertEquals(NetworkType.CONNECTED, info.constraints.requiredNetworkType)
        assertEquals(TimeUnit.MINUTES.toMillis(15), info.periodicityInfo?.repeatIntervalMillis)
        background.ensure(false)
        assertTrue(infos().all { it.state == WorkInfo.State.CANCELLED })
    }

    @Test
    fun theWorkerSucceedsEvenWithoutACore() = runBlocking {
        // 시험의 TalkloftApp 은 .so 가 없어 core 가 열리지 않는다(Unavailable) — 작업은 서버에 묻지 않고 성공으로 끝난다.
        val worker = TestListenableWorkerBuilder<SyncWorker>(context).build()
        assertEquals(ListenableWorker.Result.success(), worker.doWork())
    }
}
