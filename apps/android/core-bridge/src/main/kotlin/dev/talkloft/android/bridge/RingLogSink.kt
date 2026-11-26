package dev.talkloft.android.bridge

import android.util.Log
import dev.talkloft.ffi.LogLevel
import dev.talkloft.ffi.LogSink
import dev.talkloft.ffi.LogSinkException
import java.time.Instant

/**
 * ffi 의 [LogSink] 구현: 한 줄을 logcat 과 [ring] 에 함께 쓴다(D-72 「로그」, D-75 「로그」).
 *
 * 줄을 쓰다 실패하면 [LogSinkException.Failed] 만 던진다. ffi 는 그 줄을 버리고 하던 일을 잇는다. 다른 예외가
 * 콜백 밖으로 나가지 않게 한다(ffi.md 「겉면」: 오류 타입 밖의 예외는 Rust 쪽 패닉이 될 수 있다).
 */
class RingLogSink(
    private val ring: LogRing,
    private val writer: LogWriter = LogcatWriter,
    private val clock: () -> Instant = Instant::now,
) : LogSink {

    override fun log(level: LogLevel, target: String, message: String) {
        try {
            ring.add(formatLine(clock(), level, target, message))
            writer.write(level, target, message)
        } catch (_: Exception) {
            throw LogSinkException.Failed()
        }
    }

    companion object {
        internal fun formatLine(at: Instant, level: LogLevel, target: String, message: String): String =
            "$at ${level.name} $target: $message"
    }
}

/** logcat 으로 내보내는 자리. 시험은 가짜를 넣는다(JVM 에는 `android.util.Log` 가 없다). */
fun interface LogWriter {
    fun write(level: LogLevel, target: String, message: String)
}

object LogcatWriter : LogWriter {
    // minSdk 26 이라 태그 23자 제한이 없지만, 대상(target)은 길어 태그 하나로 묶고 줄 앞에 붙인다.
    const val TAG = "talkloft"

    override fun write(level: LogLevel, target: String, message: String) {
        val line = "$target: $message"
        when (level) {
            LogLevel.ERROR -> Log.e(TAG, line)
            LogLevel.WARN -> Log.w(TAG, line)
            LogLevel.INFO -> Log.i(TAG, line)
            LogLevel.DEBUG -> Log.d(TAG, line)
            LogLevel.TRACE -> Log.v(TAG, line)
        }
    }
}

/**
 * Kotlin 앱 코드의 로그 출구. Rust 줄과 같은 고리 버퍼·logcat 으로 간다.
 * 받아쓴 내용(`SensitiveText.expose()`)·API 키·QR 글자·설치된 앱 목록을 넣지 않는다(D-75 「로그」).
 */
class AppLog(private val sink: RingLogSink, private val maxLevel: LogLevel) {
    fun error(target: String, message: String) = emit(LogLevel.ERROR, target, message)
    fun warn(target: String, message: String) = emit(LogLevel.WARN, target, message)
    fun info(target: String, message: String) = emit(LogLevel.INFO, target, message)
    fun debug(target: String, message: String) = emit(LogLevel.DEBUG, target, message)

    private fun emit(level: LogLevel, target: String, message: String) {
        // LogLevel 은 자세하지 않은 것부터 적혀 있다(ERROR < … < TRACE).
        if (level.ordinal > maxLevel.ordinal) return
        try {
            sink.log(level, target, message)
        } catch (_: LogSinkException) {
            // 로그 실패를 다시 로그로 내지 않는다(같은 출구로 돌아온다).
        }
    }
}
