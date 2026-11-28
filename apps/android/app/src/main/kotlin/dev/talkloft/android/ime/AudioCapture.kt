package dev.talkloft.android.ime

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder

/** 마이크. 덩이마다 `onPcm(PCM16 LE 모노, 비율)` 을 녹음 스레드에서 부른다. 오디오는 디스크에 쓰지 않는다(규칙 4). */
interface AudioCapture {
    /** 열었으면 `true`. 열지 못하면(권한·장치) `false` 이고 아무것도 부르지 않는다. */
    fun start(onPcm: (ByteArray, Int) -> Unit): Boolean

    /** 녹음을 멈춘다. 돌아온 뒤에는 `onPcm` 을 더 부르지 않는다. 두 번 불러도 된다. */
    fun stop()
}

/**
 * `AudioRecord`(소스 `VOICE_RECOGNITION`, 모노 PCM16). 16 kHz 가 되면 그것, 안 되면 48·44.1 kHz — 리샘플링은 Rust 가 한다
 * (D-72). 40 ms 덩이를 읽어 넘기고 버퍼를 다시 쓴다. 파일·`cacheDir`·로그에 남기지 않는다(D-75 「녹음 흐름」).
 */
class AudioRecordCapture : AudioCapture {
    @Volatile private var running = false
    private var thread: Thread? = null
    private var record: AudioRecord? = null

    // 권한은 부르는 쪽(KeyboardController)이 먼저 본다. 없으면 열기가 실패하고 false 다.
    @SuppressLint("MissingPermission")
    override fun start(onPcm: (ByteArray, Int) -> Unit): Boolean {
        stop()
        for (rate in RATES) {
            val min = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
            if (min <= 0) continue
            val chunk = rate / 25 * 2 // 40 ms, PCM16
            val r = try {
                AudioRecord(
                    MediaRecorder.AudioSource.VOICE_RECOGNITION,
                    rate,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    maxOf(min, chunk * 4),
                )
            } catch (ignored: RuntimeException) {
                continue
            }
            if (r.state != AudioRecord.STATE_INITIALIZED) {
                r.release()
                continue
            }
            try {
                r.startRecording()
            } catch (ignored: IllegalStateException) {
                r.release()
                continue
            }
            if (r.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
                r.release()
                continue
            }
            record = r
            running = true
            thread = Thread({ pump(r, rate, chunk, onPcm) }, "talkloft-mic").apply { start() }
            return true
        }
        return false
    }

    private fun pump(r: AudioRecord, rate: Int, chunk: Int, onPcm: (ByteArray, Int) -> Unit) {
        val buffer = ByteArray(chunk)
        while (running) {
            val n = r.read(buffer, 0, buffer.size)
            if (n <= 0) {
                if (n < 0) break
                continue
            }
            val even = n - n % 2
            if (even == 0 || !running) continue
            // feed 는 바이트를 Rust 로 복사한다. 그래서 같은 버퍼를 다음 덩이에 다시 쓴다.
            onPcm(if (even == buffer.size) buffer else buffer.copyOf(even), rate)
        }
    }

    override fun stop() {
        running = false
        thread?.let { if (it !== Thread.currentThread()) it.join(500) }
        thread = null
        record?.let {
            runCatching { it.stop() }
            it.release()
        }
        record = null
    }

    private companion object {
        val RATES = intArrayOf(16_000, 48_000, 44_100)
    }
}
