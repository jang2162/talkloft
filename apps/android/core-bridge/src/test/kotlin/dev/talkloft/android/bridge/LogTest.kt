package dev.talkloft.android.bridge

import dev.talkloft.ffi.LogLevel
import dev.talkloft.ffi.LogSinkException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class LogTest {
    private val at = Instant.parse("2026-11-26T00:00:00Z")

    @Test
    fun ringKeepsTheNewestLinesInOrder() {
        val ring = LogRing(3)
        assertEquals(emptyList<String>(), ring.snapshot())
        listOf("a", "b").forEach(ring::add)
        assertEquals(listOf("a", "b"), ring.snapshot())
        listOf("c", "d", "e").forEach(ring::add)
        assertEquals(listOf("c", "d", "e"), ring.snapshot())
        ring.clear()
        assertEquals(emptyList<String>(), ring.snapshot())
    }

    @Test
    fun defaultRingHoldsFiveHundredLines() {
        val ring = LogRing()
        repeat(501) { ring.add("line $it") }
        val lines = ring.snapshot()
        assertEquals(500, lines.size)
        assertEquals("line 1", lines.first())
        assertEquals("line 500", lines.last())
    }

    @Test
    fun sinkWritesToRingAndWriter() {
        val ring = LogRing()
        val written = mutableListOf<String>()
        val sink = RingLogSink(ring, { level, target, message -> written += "$level $target $message" }, { at })
        sink.log(LogLevel.INFO, "talkloft_host::assembly", "built len=3")
        assertEquals(listOf("2026-11-26T00:00:00Z INFO talkloft_host::assembly: built len=3"), ring.snapshot())
        assertEquals(listOf("INFO talkloft_host::assembly built len=3"), written)
    }

    @Test
    fun writerFailureBecomesLogSinkFailedOnly() {
        val ring = LogRing()
        val sink = RingLogSink(ring, { _, _, _ -> throw IllegalStateException("logcat gone") }, { at })
        var thrown: Throwable? = null
        try {
            sink.log(LogLevel.WARN, "t", "m")
        } catch (e: Throwable) {
            thrown = e
        }
        assertTrue(thrown is LogSinkException.Failed)
        // 고리 버퍼에는 이미 들어갔다 — 진단 정보는 logcat 이 실패해도 그 줄을 갖는다.
        assertEquals(1, ring.snapshot().size)
    }

    @Test
    fun appLogDropsLinesMoreDetailedThanMaxLevelAndSwallowsSinkFailure() {
        val ring = LogRing()
        val log = AppLog(RingLogSink(ring, { _, _, _ -> }, { at }), LogLevel.INFO)
        log.debug("t", "dropped")
        log.info("t", "kept")
        log.error("t", "kept too")
        assertEquals(2, ring.snapshot().size)

        val failing = AppLog(RingLogSink(LogRing(), { _, _, _ -> throw IllegalStateException() }, { at }), LogLevel.INFO)
        failing.warn("t", "does not throw")
    }
}
