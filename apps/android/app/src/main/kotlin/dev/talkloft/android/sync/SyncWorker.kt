package dev.talkloft.android.sync

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import dev.talkloft.android.CoreState
import dev.talkloft.android.TalkloftApp
import dev.talkloft.ffi.SyncTrigger
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import java.util.concurrent.TimeUnit

/**
 * 15분 주기 동기화(D-72 사용자 결정 4, D-75 작업 E). 조건은 「네트워크 연결됨」. Doze·제조사 백그라운드 제한이 주기를 미룰 수
 * 있다 — 동기화 화면이 그것을 적는다. 프로세스가 이 작업 때문에 떴으면 core 가 열리기를 기다린다. 서버에 물을지는 Rust 가
 * 정하고(연결 안 함·첫 동기화 고르기 기다림·겹침이면 묻지 않음), 실패해도 성공으로 끝낸다 — 다음 주기가 다시 한다.
 */
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext as? TalkloftApp ?: return Result.success()
        withTimeoutOrNull(CORE_WAIT_MS) { app.core.first { it !is CoreState.Opening } } ?: return Result.success()
        app.sync.run(SyncTrigger.PERIODIC)
        return Result.success()
    }

    companion object {
        /** 이 작업의 이름(하나만 둔다). */
        const val NAME = "talkloft-sync"
        const val PERIOD_MINUTES = 15L
        private const val CORE_WAIT_MS = 30_000L
    }
}

/** WorkManager 로 [SyncWorker] 를 두고 지운다. */
class WorkManagerBackgroundSync(private val context: Context) : BackgroundSync {
    override fun ensure(connected: Boolean) {
        val work = WorkManager.getInstance(context)
        if (!connected) {
            work.cancelUniqueWork(SyncWorker.NAME)
            return
        }
        val request = PeriodicWorkRequestBuilder<SyncWorker>(SyncWorker.PERIOD_MINUTES, TimeUnit.MINUTES)
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .build()
        // 이미 있으면 그대로 둔다(앱을 열 때마다 주기를 처음부터 다시 세지 않는다).
        work.enqueueUniquePeriodicWork(SyncWorker.NAME, ExistingPeriodicWorkPolicy.KEEP, request)
    }
}
