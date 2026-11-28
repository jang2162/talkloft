package dev.talkloft.android.sync

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.annotation.Config

/** 연결 코드 「복사」(D-75 작업 E): 민감 표시, 60초 뒤 아직 그 코드면 지우기, 다른 것을 복사했으면 건드리지 않기, 뒤에서는 기다리기. */
@RunWith(AndroidJUnit4::class)
class LinkCodeClipboardTest {
    private class FakePort : ClipPort {
        var clip: String? = null
        var mark: ClipMark? = null
        var readable = true
        var stamp = 0L
        override fun put(text: CharSequence, label: String): ClipMark {
            clip = text.toString()
            return ClipMark(label, ++stamp).also { mark = it }
        }
        override fun holds(mark: ClipMark): Boolean? = if (!readable) null else this.mark == mark
        override fun clear() {
            clip = null
            mark = null
        }
        fun copyElsewhere(text: String) {
            clip = text
            mark = ClipMark("other", ++stamp)
        }
    }

    private var now = 0L
    private val port = FakePort()
    private val clipboard = LinkCodeClipboard(port) { now }

    @Test
    fun theCodeIsClearedAfterAMinuteIfTheClipboardStillHoldsIt() {
        clipboard.copy("talkloft-sync:1?code")
        now += LinkCodeClipboard.CLEAR_AFTER_MS - 1
        assertFalse(clipboard.check())
        assertEquals("talkloft-sync:1?code", port.clip)
        now += 1
        assertTrue(clipboard.check())
        assertNull(port.clip)
        assertFalse(clipboard.waiting)
    }

    @Test
    fun somethingCopiedLaterIsLeftAlone() {
        clipboard.copy("talkloft-sync:1?code")
        port.copyElsewhere("my own note")
        now += LinkCodeClipboard.CLEAR_AFTER_MS
        assertFalse(clipboard.check())
        assertEquals("my own note", port.clip)
        assertFalse(clipboard.waiting)
    }

    @Test
    fun inTheBackgroundItWaitsUntilTheAppComesBack() {
        clipboard.copy("talkloft-sync:1?code")
        port.readable = false
        now += LinkCodeClipboard.CLEAR_AFTER_MS * 3
        assertFalse(clipboard.check())
        assertTrue("읽지 못하면 남의 것일 수 있어 지우지 않고 기다린다", clipboard.waiting)
        port.readable = true
        assertTrue(clipboard.check())
        assertNull(port.clip)
    }

    @Test
    @Config(sdk = [34])
    fun theAndroidClipIsMarkedSensitiveAndClearedWhenStillOurs() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val manager = context.getSystemService(ClipboardManager::class.java)
        val android = AndroidClipPort(context) { true }
        val mark = android.put("talkloft-sync:1?code", LinkCodeClipboard.LABEL)
        val description = manager.primaryClipDescription!!
        assertEquals(LinkCodeClipboard.LABEL, description.label)
        assertTrue(description.extras!!.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE))
        assertEquals(true, android.holds(mark))
        android.clear()
        assertFalse(manager.hasPrimaryClip() && manager.primaryClip?.getItemAt(0)?.text == "talkloft-sync:1?code")
    }
}
