package dev.talkloft.android.ui

import android.Manifest
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.talkloft.android.R
import dev.talkloft.android.bridge.Talkloft

/**
 * 첫 실행 안내(D-75 「첫 실행 안내」, 데스크톱 D-23 의 모바일 꼴). 위에 진행(「2 / 6」)과 「나중에 하기」, 아래에 고정 줄(이전 ·
 * 건너뛰기 · 다음). 「다음」은 그 단계가 끝났을 때만 가고([stepDone]), 끝나지 않은 단계는 「건너뛰기」로 넘어간다.
 * 「다음」·「건너뛰기」·「나중에 하기」는 설정을 쓰지 않는다 — 설정은 단계 안에서 사람이 저장할 때만 쓴다.
 * [full] 이면(홈의 「설정 도우미 다시 실행」) 전체 안내를 처음부터, 아니면 저장된 모드와 기록을 따른다.
 */
@Composable
fun OnboardingScreen(talkloft: Talkloft, env: AppEnv, onClose: () -> Unit, full: Boolean) {
    val resumed = env.resumeCount()
    var state by remember {
        val stored = env.onboarding.loadOrCreate(talkloft.startup().settingsCreated)
        val s = if (full) OnboardingState(OnboardingMode.FULL, completed = false, records = emptyMap()) else stored
        mutableStateOf(s.also(env.onboarding::save))
    }
    // 단계 목록은 처음 연 때 정한다(된 단계가 사라져 번호가 흔들리지 않게).
    val steps = remember {
        visibleSteps(
            state.mode,
            env.device.keyboardEnabled(),
            env.device.micGranted(),
            hasStt(talkloft.deviceSettings(), talkloft.pipelineSettings()),
        ).ifEmpty { listOf(OnboardingStep.TRY) }
    }
    var index by rememberSaveable { mutableStateOf(steps.indexOf(firstOpenStep(steps, state)).coerceAtLeast(0)) }
    val step = steps[index]
    // 단계 안에서 저장하거나 연결하면 늘어 끝났는지 다시 읽는다. 시스템 설정에서 돌아온 것은 resumed 가 맡는다.
    var changes by remember { mutableIntStateOf(0) }
    val done = remember(step, resumed, changes) {
        stepDone(
            step,
            StepFacts(
                keyboardEnabled = env.device.keyboardEnabled(),
                micGranted = env.device.micGranted(),
                hasStt = runCatching { hasStt(talkloft.deviceSettings(), talkloft.pipelineSettings()) }.getOrDefault(false),
                syncConnected = runCatching { talkloft.syncStatus().connection != null }.getOrDefault(false),
            ),
        )
    }
    fun record(r: StepRecord) {
        state = state.record(step, r)
        if (index == steps.lastIndex) {
            state = state.copy(completed = true)
            env.onboarding.save(state)
            onClose()
        } else {
            env.onboarding.save(state)
            index++
        }
    }
    val skippable = step != OnboardingStep.DATA && step != OnboardingStep.TRY && !done
    ScreenFrame(
        stringResource(R.string.onb_title),
        onBack = null,
        bottomBar = {
            Surface(tonalElevation = 3.dp) {
                Row(
                    Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    OutlinedButton(onClick = { index-- }, enabled = index > 0, modifier = Modifier.testTag("onb_prev")) {
                        Text(stringResource(R.string.onb_prev))
                    }
                    if (skippable) {
                        TextButton(onClick = { record(StepRecord.SKIPPED) }, modifier = Modifier.testTag("onb_skip")) {
                            Text(stringResource(R.string.onb_skip))
                        }
                    }
                    ActionButton(
                        stringResource(if (index == steps.lastIndex) R.string.onb_finish else R.string.onb_next),
                        tag = "onb_next",
                        enabled = done,
                    ) { record(StepRecord.DONE) }
                }
            }
        },
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(stringResource(R.string.onb_progress, index + 1, steps.size), modifier = Modifier.testTag("onb_progress"))
            TextButton(onClick = onClose, modifier = Modifier.testTag("onb_later")) { Text(stringResource(R.string.onb_later)) }
        }
        LinearProgressIndicator(progress = { (index + 1f) / steps.size }, modifier = Modifier.fillMaxWidth())
        // resumed 를 읽어 시스템 설정에서 돌아오면 다시 그린다(키보드 켜짐·권한).
        StepBody(step, talkloft, env, resumed, onChanged = { changes++ })
        // 건너뛸 수 있는 동안만 건너뛰면 무엇이 남는지 적는다(끝난 단계에는 「건너뛰기」가 없다).
        if (skippable || step == OnboardingStep.DATA || step == OnboardingStep.TRY) Hint(stringResource(skipHint(step)))
    }
}

private fun skipHint(step: OnboardingStep): Int = when (step) {
    OnboardingStep.KEYBOARD -> R.string.onb_skip_keyboard
    OnboardingStep.MIC -> R.string.onb_skip_mic
    OnboardingStep.PROCESSING -> R.string.onb_skip_processing
    OnboardingStep.SYNC -> R.string.onb_skip_sync
    OnboardingStep.DATA, OnboardingStep.TRY -> R.string.onb_skip_none
}

@Composable
private fun StepBody(step: OnboardingStep, talkloft: Talkloft, env: AppEnv, resumed: Int, onChanged: () -> Unit) {
    when (step) {
        OnboardingStep.DATA -> {
            SectionTitle(stringResource(R.string.onb_data_title))
            Text(stringResource(R.string.onb_data_body))
            Hint(stringResource(R.string.onb_data_detail))
        }
        OnboardingStep.KEYBOARD -> {
            SectionTitle(stringResource(R.string.onb_keyboard_title))
            Text(stringResource(R.string.onb_keyboard_body))
            val enabled = remember(resumed) { env.device.keyboardEnabled() }
            Text(
                stringResource(if (enabled) R.string.onb_keyboard_on else R.string.onb_keyboard_off),
                modifier = Modifier.testTag("onb_keyboard_state"),
            )
            Row {
                ActionButton(stringResource(R.string.onb_keyboard_open), tag = "onb_keyboard_open") { env.device.openInputMethodSettings() }
                OutlinedButton(onClick = env.device::showInputMethodPicker) { Text(stringResource(R.string.onb_keyboard_pick)) }
            }
        }
        OnboardingStep.MIC -> {
            SectionTitle(stringResource(R.string.onb_mic_title))
            Text(stringResource(R.string.onb_mic_body))
            var granted by remember(resumed) { mutableStateOf(env.device.micGranted()) }
            var denied by remember { mutableStateOf(false) }
            val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
                granted = it
                denied = !it
                onChanged()
            }
            Text(stringResource(if (granted) R.string.onb_mic_on else R.string.onb_mic_off), modifier = Modifier.testTag("onb_mic_state"))
            if (!granted) {
                ActionButton(stringResource(R.string.onb_mic_ask), tag = "onb_mic_ask") { launcher.launch(Manifest.permission.RECORD_AUDIO) }
                if (denied) {
                    Hint(stringResource(R.string.onb_mic_denied))
                    OutlinedButton(onClick = env.device::openAppDetails) { Text(stringResource(R.string.onb_app_details)) }
                }
            }
        }
        OnboardingStep.PROCESSING -> {
            SectionTitle(stringResource(R.string.onb_processing_title))
            Text(stringResource(R.string.onb_processing_body))
            var way by rememberSaveable { mutableStateOf<String?>(null) }
            Choice(
                listOf("relay", "direct"),
                way,
                label = { stringResource(if (it == "relay") R.string.onb_way_relay else R.string.onb_way_direct) },
                tag = { "onb_way_$it" },
            ) { way = it }
            when (way) {
                "relay" -> RelayEditor(talkloft, env, onChanged = onChanged)
                "direct" -> {
                    SttProviderEditor(talkloft, onSaved = onChanged)
                    SectionTitle(stringResource(R.string.screen_llm))
                    LlmEditor(talkloft)
                }
            }
        }
        OnboardingStep.SYNC -> {
            SectionTitle(stringResource(R.string.onb_sync_title))
            Text(stringResource(R.string.onb_sync_body))
            SyncEditor(talkloft, env, onChanged = onChanged)
            Hint(stringResource(R.string.sync_not_backup))
            // 연결 흐름을 마치지 않고 다음 단계로 가면 기다림을 풀고 곧 한 번 동기화한다(기본: 합치기). 화면 돌리기는 떠난 것이 아니다.
            val activity = LocalContext.current.findActivity()
            DisposableEffect(Unit) {
                onDispose {
                    if (activity?.isChangingConfigurations != true) {
                        if (talkloft.syncLeaveFlow()) env.sync.requestSync()
                        env.sync.tasks.forget()
                    }
                }
            }
        }
        OnboardingStep.TRY -> {
            SectionTitle(stringResource(R.string.onb_try_title))
            Text(stringResource(R.string.onb_try_body))
            // 받아쓴 글은 화면 상태에만 둔다(저장 상태·로그에 남기지 않는다).
            var text by remember { mutableStateOf("") }
            OutlinedTextField(value = text, onValueChange = { text = it }, modifier = Modifier.fillMaxWidth().testTag("onb_try_field"))
            OutlinedButton(onClick = env.device::showInputMethodPicker) { Text(stringResource(R.string.onb_keyboard_pick)) }
            if (text.isNotBlank() && env.device.keyboardSelected()) {
                Text(stringResource(R.string.onb_try_done), modifier = Modifier.testTag("onb_try_done"))
            }
        }
    }
}
