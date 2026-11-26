package dev.talkloft.android

import dev.talkloft.android.bridge.OpenResult
import dev.talkloft.android.bridge.Talkloft

/** 화면이 보는 core 의 상태. 문구는 [statusText] 가 코드로 고른다. */
sealed interface CoreState {
    data object Opening : CoreState
    data class Ready(val talkloft: Talkloft) : CoreState
    data class Unavailable(val code: String) : CoreState
    data class Failed(val kind: String, val code: String) : CoreState

    companion object {
        fun from(result: OpenResult): CoreState = when (result) {
            is OpenResult.Opened -> Ready(result.talkloft)
            is OpenResult.Unavailable -> Unavailable(result.code)
            is OpenResult.Failed -> Failed(result.kind, result.code)
        }

        /** 로그용 한 줄. 갈래와 코드뿐이다. */
        fun describe(result: OpenResult): String = when (result) {
            is OpenResult.Opened -> "opened"
            is OpenResult.Unavailable -> "unavailable code=${result.code}"
            is OpenResult.Failed -> "failed kind=${result.kind} code=${result.code}"
        }
    }
}
