package dev.talkloft.android

import android.os.Bundle
import androidx.annotation.StringRes
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import dev.talkloft.android.bridge.FakeTalkloft
import dev.talkloft.android.bridge.TalkloftLoader

/**
 * 런처 화면이자 IME 의 설정 화면(D-75 「앱 구성」). 지금은 골격이라 core 상태 한 줄만 보인다 —
 * 첫 실행·설정·기록 화면은 작업 D·E 가 이 자리에 얹는다.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TalkloftApp
        setContent {
            val state by app.core.collectAsState()
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    CoreStatus(state)
                }
            }
        }
    }
}

@Composable
fun CoreStatus(state: CoreState) {
    val message = statusMessage(state)
    Column(modifier = Modifier.padding(24.dp)) {
        Text(text = stringResource(R.string.core_status_title), style = MaterialTheme.typography.titleLarge)
        Text(text = stringResource(message.resId, *message.args), modifier = Modifier.padding(top = 8.dp))
    }
}

/** 상태 → 문자열 자원과 인자. 문구는 오류 코드로 고른다(D-72 「오류」: Rust 는 문장을 넘기지 않는다). */
class StatusMessage(@StringRes val resId: Int, vararg val args: Any)

fun statusMessage(state: CoreState): StatusMessage = when (state) {
    CoreState.Opening -> StatusMessage(R.string.core_status_opening)
    is CoreState.Ready -> StatusMessage(R.string.core_status_ready, state.talkloft.deviceId())
    is CoreState.Unavailable -> when (state.code) {
        TalkloftLoader.CODE_MISMATCH -> StatusMessage(R.string.core_status_mismatch)
        TalkloftLoader.CODE_PLATFORM_TLS -> StatusMessage(R.string.core_status_platform_tls)
        else -> StatusMessage(R.string.core_status_no_library)
    }
    is CoreState.Failed -> StatusMessage(R.string.core_status_failed, state.kind, state.code)
}

@Preview
@Composable
private fun CoreStatusPreview() {
    MaterialTheme { CoreStatus(CoreState.Ready(FakeTalkloft())) }
}
