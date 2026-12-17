package dev.talkloft.android.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.WindowManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import dev.talkloft.android.R

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScreenFrame(
    title: String,
    onBack: (() -> Unit)?,
    /** 내용이 길어도 내리지 않고 보이는 아래 고정 줄(첫 실행의 이전 · 건너뛰기 · 다음). */
    bottomBar: @Composable () -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Scaffold(
        bottomBar = bottomBar,
        topBar = {
            TopAppBar(
                title = { Text(title) },
                navigationIcon = {
                    if (onBack != null) {
                        TextButton(onClick = onBack, modifier = Modifier.testTag("nav_back")) {
                            Text(stringResource(R.string.nav_back))
                        }
                    }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            content = content,
        )
    }
}

/**
 * 되돌릴 수 없는 지우기의 확인 줄: [question], 빨간 동작 단추([action], 태그 `<tag>_confirm`), 「취소」(`<tag>_cancel`).
 * 지우기 단추를 누르면 그 자리 바로 아래에 이 줄을 펴고, 동작 단추를 눌러야 지운다 — 동기화 「연결 끊기」와 같은 자리 확인이다.
 *
 * 화면 읽기: 물음은 정중한 라이브 영역이라 줄이 뜰 때 읽힌다. 초점을 「취소」로 옮기는 쪽은 고르지 않았다 — Compose 의 단추는
 * 터치 모드에서 입력 초점을 받지 않아(`clickable` 은 키보드 모드에서만 초점을 받는다) `FocusRequester` 로 옮겨지지 않는다.
 * 부르는 쪽은 지우기 단추를 지우지 말고 꺼진 채 남긴다 — 초점이 있던 노드가 사라지면 화면 읽기의 초점이 갈 곳을 잃는다.
 */
@Composable
fun ConfirmLine(question: String, action: String, tag: String, onConfirm: () -> Unit, onCancel: () -> Unit) {
    Text(
        question,
        style = MaterialTheme.typography.bodyMedium,
        modifier = Modifier.testTag("${tag}_question").semantics { liveRegion = LiveRegionMode.Polite },
    )
    Row(verticalAlignment = Alignment.CenterVertically) {
        Button(
            onClick = onConfirm,
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.error,
                contentColor = MaterialTheme.colorScheme.onError,
            ),
            modifier = Modifier.testTag("${tag}_confirm"),
        ) { Text(action) }
        TextButton(onClick = onCancel, modifier = Modifier.testTag("${tag}_cancel")) { Text(stringResource(R.string.action_cancel)) }
    }
}

/** 지울 수 있는 목록 한 줄(사전의 용어·치환 규칙). 「지우기」(태그 [tag])는 [ConfirmLine] 을 거쳐야 [onRemove] 를 부른다. */
@Composable
fun RemovableRow(text: String, tag: String, question: String, onRemove: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(text, modifier = Modifier.weight(1f))
            TextButton(onClick = { asking = true }, enabled = !asking, modifier = Modifier.testTag(tag)) {
                Text(stringResource(R.string.action_remove))
            }
        }
        if (asking) {
            ConfirmLine(
                question,
                stringResource(R.string.action_remove),
                tag,
                onConfirm = {
                    asking = false
                    onRemove()
                },
                onCancel = { asking = false },
            )
        }
    }
}

@Composable
fun SectionTitle(text: String) {
    Text(text, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp))
}

@Composable
fun Hint(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
fun MessageLine(message: Message?, error: Boolean = false) {
    if (message == null) return
    Text(
        stringResource(message.resId, *message.args),
        style = MaterialTheme.typography.bodyMedium,
        color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
        modifier = Modifier.testTag(if (error) "message_error" else "message"),
    )
}

/** 누르면 [onClick] 하는 한 줄(설정 목록·준비 상태). */
@Composable
fun NavRow(title: String, subtitle: String? = null, tag: String? = null, onClick: () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 10.dp)
            .let { if (tag != null) it.testTag(tag) else it },
    ) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        if (subtitle != null) Hint(subtitle)
    }
    HorizontalDivider()
}

@Composable
fun SwitchRow(title: String, checked: Boolean, enabled: Boolean = true, tag: String? = null, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(title, modifier = Modifier.weight(1f))
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            enabled = enabled,
            modifier = if (tag != null) Modifier.testTag(tag) else Modifier,
        )
    }
}

@Composable
fun TextRow(label: String, value: String, tag: String? = null, keyboard: KeyboardType = KeyboardType.Uri, onChange: (String) -> Unit) {
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard),
        modifier = Modifier
            .fillMaxWidth()
            .let { if (tag != null) it.testTag(tag) else it },
    )
}

/**
 * 키·토큰 칸(D-75 「키 넣기」): 가려진 입력 칸(붙여넣기 가능). 칸이 화면에 있는 동안 창에 `FLAG_SECURE` 를 걸어 화면 녹화·최근
 * 앱 미리보기를 막는다. 값은 화면 상태(`remember`)에만 두고 저장 상태(`rememberSaveable`)에 넣지 않는다 — 부르는 쪽이 저장한 뒤
 * 칸을 비운다.
 */
@Composable
fun SecretField(label: String, value: String, tag: String, onChange: (String) -> Unit) {
    SecureWindow()
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
        modifier = Modifier
            .fillMaxWidth()
            .testTag(tag),
    )
}

/** 이 구성이 화면에 있는 동안 창에 `FLAG_SECURE`. 여러 칸이 함께 있어도 마지막 칸이 사라질 때 푼다. */
@Composable
fun SecureWindow() {
    val activity = LocalContext.current.findActivity()
    DisposableEffect(activity) {
        val window = activity?.window
        if (window != null) SecureCount.acquire(window)
        onDispose { if (window != null) SecureCount.release(window) }
    }
}

/** `FLAG_SECURE` 를 건 칸 수. 메인 스레드에서만 바뀐다. */
object SecureCount {
    private val counts = mutableMapOf<android.view.Window, Int>()

    fun acquire(window: android.view.Window) {
        val n = (counts[window] ?: 0) + 1
        counts[window] = n
        if (n == 1) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    fun release(window: android.view.Window) {
        val n = (counts[window] ?: 1) - 1
        if (n <= 0) {
            counts.remove(window)
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            counts[window] = n
        }
    }
}

tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
