package dev.talkloft.android.sync

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle

/**
 * 연결 코드 「복사」(D-75 작업 E, 데스크톱 `sync_copy_link_code` 와 같은 규칙): 민감 표시(Android 13 이상
 * `EXTRA_IS_SENSITIVE` — 클립보드 미리보기·기록에 내용이 보이지 않음)와 함께 올리고, [CLEAR_AFTER_MS] 뒤 클립보드가 아직 그
 * 코드면 지운다. 그사이 다른 것을 복사했으면 건드리지 않는다.
 *
 * Android 10 이상은 앞에 있지 않은 앱이 클립보드를 읽지 못한다. 그래서 그때 아직 이 코드인지 알 수 없으면 지우지 않고 기다렸다가
 * 앱이 다시 앞에 올 때([check], `MainActivity.onResume`) 본다 — 남의 클립을 지우지 않는 쪽을 고른다(판단 기록).
 */
class LinkCodeClipboard(private val port: ClipPort, private val now: () -> Long = System::currentTimeMillis) {
    private var pending: Pending? = null
    private val lock = Any()

    private class Pending(val mark: ClipMark, val copiedAt: Long)

    /** 올리고 지울 때를 기억한다. 화면은 [CLEAR_AFTER_MS] 뒤 [check] 를 부르게 한다. */
    fun copy(code: CharSequence) {
        val mark = port.put(code, LABEL)
        synchronized(lock) { pending = Pending(mark, now()) }
    }

    /**
     * 지울 때가 지났으면: 클립보드가 아직 그 코드면 지우고, 다른 것이면 잊고, 읽지 못하면(뒤에 있음) 다음 [check] 까지 기다린다.
     * 지웠으면 `true`.
     */
    fun check(): Boolean = synchronized(lock) {
        val p = pending ?: return false
        if (now() - p.copiedAt < CLEAR_AFTER_MS) return false
        when (port.holds(p.mark)) {
            true -> {
                port.clear()
                pending = null
                true
            }
            false -> {
                pending = null
                false
            }
            null -> false
        }
    }

    /** 지울 것이 남았는가(시험). */
    val waiting: Boolean get() = synchronized(lock) { pending != null }

    companion object {
        /** 데스크톱 `LINK_CODE_CLIPBOARD_SECS` 와 같은 60초. */
        const val CLEAR_AFTER_MS = 60_000L
        const val LABEL = "talkloft-sync-link"
    }
}

/** 클립보드에 올린 것 하나를 알아보는 표(라벨과 올린 시각). 내용은 없다. */
data class ClipMark(val label: String, val timestamp: Long)

/** 클립보드의 OS 몫. 시험은 가짜를 넣는다. */
interface ClipPort {
    fun put(text: CharSequence, label: String): ClipMark

    /** 지금 클립보드가 [mark] 의 것인가. 읽지 못하면(앞에 있지 않음) `null`. */
    fun holds(mark: ClipMark): Boolean?

    fun clear()
}

/** Android `ClipboardManager`. [foreground] 는 이 앱의 화면이 앞에 있는가다(뒤에서는 클립보드를 읽지 못한다). */
class AndroidClipPort(private val context: Context, private val foreground: () -> Boolean) : ClipPort {
    private val manager get() = context.getSystemService(ClipboardManager::class.java)

    override fun put(text: CharSequence, label: String): ClipMark {
        val clip = ClipData.newPlainText(label, text)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        }
        manager?.setPrimaryClip(clip)
        // 올린 시각은 시스템이 붙인다(API 26+). 바로 읽어 표로 쓴다 — 지금은 이 앱이 앞에 있다(사람이 「복사」를 눌렀다).
        val stamp = manager?.primaryClipDescription?.timestamp ?: 0L
        return ClipMark(label, stamp)
    }

    override fun holds(mark: ClipMark): Boolean? {
        val m = manager ?: return null
        val description = m.primaryClipDescription
        if (description == null) return if (foreground()) false else null
        return description.label?.toString() == mark.label && description.timestamp == mark.timestamp
    }

    override fun clear() {
        val m = manager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) m.clearPrimaryClip() else m.setPrimaryClip(ClipData.newPlainText("", ""))
    }
}
