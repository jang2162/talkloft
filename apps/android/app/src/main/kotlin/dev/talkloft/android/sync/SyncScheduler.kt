package dev.talkloft.android.sync

import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.SyncTrigger
import dev.talkloft.ffi.TalkloftException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * 동기화를 부르는 때(D-72 「동기화를 Android 에서 돌리는 때」, D-75 작업 E). 앱 프로세스에 하나다([dev.talkloft.android.TalkloftApp]).
 *
 * - [trigger]: IME 가 뜰 때(`KEYBOARD`), 설정 화면을 열 때(`SETTINGS_OPENED`), WorkManager(`PERIODIC`, [SyncWorker]).
 *   서버에 물을지는 Rust(`sync_on`)가 정한다 — 연결 안 함·첫 동기화 고르기 기다림·겹침·IME 1분 간격이면 묻지 않는다.
 * - [changed]: 설정이 바뀌었다. [CHANGE_DELAY_MS] 동안 더 바뀌지 않으면 `CHANGED` 로 한 번 부른다(프로세스가 살아 있을 때만).
 *
 * 모두 [scope] 에서 돈다 — 받아쓰기·화면은 기다리지 않는다. 실패는 종류 코드만 [log] 에 남긴다(값은 없다).
 * 한 번 돈 뒤 연결 상태로 주기 작업을 맞춘다([background]): 다른 데서 끊긴 연결이면 작업을 지운다.
 */
class SyncScheduler(
    private val scope: CoroutineScope,
    private val talkloft: () -> Talkloft?,
    private val background: BackgroundSync,
    private val log: (String) -> Unit,
) {
    private var pendingChange: Job? = null
    private val lock = Any()

    fun trigger(trigger: SyncTrigger): Job = scope.launch { run(trigger) }

    /** 설정이 바뀌었다. 5초 안에 또 바뀌면 처음부터 다시 센다. */
    fun changed() {
        synchronized(lock) {
            pendingChange?.cancel()
            pendingChange = scope.launch {
                delay(CHANGE_DELAY_MS)
                run(SyncTrigger.CHANGED)
            }
        }
    }

    /** 한 번 부른다. 서버에 물었으면 `true`. [SyncWorker] 는 이것을 기다린다. */
    suspend fun run(trigger: SyncTrigger): Boolean {
        val t = talkloft() ?: return false
        val ran = try {
            t.syncOn(trigger) != null
        } catch (e: TalkloftException.Sync) {
            log("sync ${trigger.name.lowercase()} failed: ${e.code}")
            true
        } catch (e: TalkloftException) {
            log("sync ${trigger.name.lowercase()} failed: ${e.javaClass.simpleName}")
            false
        }
        ensureSchedule(t)
        return ran
    }

    /** 연결돼 있으면 주기 작업을 두고, 아니면 지운다(연결·끊기 뒤에도 화면이 부른다). */
    fun ensureSchedule(t: Talkloft? = talkloft()) {
        val connected = runCatching { t?.syncStatus()?.connection != null }.getOrDefault(false)
        background.ensure(connected)
    }

    companion object {
        /** 바뀐 뒤 이만큼 더 바뀌지 않으면 동기화한다(D-71 「언제 도는가」, 데스크톱과 같은 5초). */
        const val CHANGE_DELAY_MS = 5_000L
    }
}

/** 백그라운드 주기 작업(WorkManager, D-72 사용자 결정 4). 시험은 가짜를 넣는다. */
fun interface BackgroundSync {
    /** [connected] 면 15분 주기 작업을 하나 두고(이미 있으면 그대로), 아니면 지운다. */
    fun ensure(connected: Boolean)
}
