package dev.talkloft.android.bridge

/**
 * 최근 로그 줄을 메모리에만 둔다(D-75 「진단 정보 내보내기」). Android 에는 파일 로그가 없으므로(D-72) 진단
 * 정보는 이 고리 버퍼를 내보낸다. 가득 차면 가장 오래된 줄을 버린다. 프로세스가 끝나면 사라진다.
 *
 * 들어오는 줄은 이미 가려진 것이어야 한다 — Rust 줄은 ffi 가 가리고, Kotlin 줄은 [AppLog] 를 쓰는 코드가
 * `SensitiveText.expose()` 결과·키·QR 글자·설치된 앱 목록을 넣지 않는다(D-75 「로그」).
 */
class LogRing(val capacity: Int = DEFAULT_CAPACITY) {
    init {
        require(capacity > 0) { "capacity must be positive" }
    }

    private val lines = arrayOfNulls<String>(capacity)
    private var next = 0
    private var size = 0

    @Synchronized
    fun add(line: String) {
        lines[next] = line
        next = (next + 1) % capacity
        if (size < capacity) size++
    }

    /** 오래된 것부터 차례로. */
    @Synchronized
    fun snapshot(): List<String> {
        val start = (next - size + capacity) % capacity
        return List(size) { lines[(start + it) % capacity]!! }
    }

    @Synchronized
    fun clear() {
        lines.fill(null)
        next = 0
        size = 0
    }

    companion object {
        const val DEFAULT_CAPACITY = 500
    }
}
