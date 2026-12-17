package dev.talkloft.android.ime

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.unit.dp
import dev.talkloft.android.R
import dev.talkloft.android.bridge.PreviewSegment
import dev.talkloft.ffi.ProfileChoiceSource
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * 받아쓰기 전용 키보드(D-75 「키보드 모양」): 위 줄(프로필 칩 · 기록하지 않음), 알림 줄, 마이크 단추(음량 고리)와 상태 ·
 * 지난 시간(미리보기 띠가 열리면 그 자리를 띠가 쓴다), 아래 줄(키보드 바꾸기 · 띄어쓰기 · 지우기 · 엔터 · 녹음 중에만 취소). 높이는 글자 키보드와 비슷하게 둔다.
 */
@Composable
fun KeyboardScreen(
    controller: KeyboardController,
    now: () -> Long,
    onSwitchKeyboard: () -> Unit,
    onOpenApp: () -> Unit,
    onOpenHistory: () -> Unit = onOpenApp,
    onOpenNetworkSettings: () -> Unit = {},
) {
    val ui by controller.ui.collectAsState()
    MaterialTheme {
        Surface(tonalElevation = 2.dp) {
            Column(
                modifier = Modifier.fillMaxWidth().height(260.dp).padding(horizontal = 8.dp, vertical = 6.dp),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                TopRow(ui, onChoose = controller::chooseProfile)
                NoticeLine(ui, controller, onOpenApp, onOpenHistory, onOpenNetworkSettings)
                val preview = ui.preview
                if (preview != null) {
                    PreviewStrip(preview, controller, modifier = Modifier.weight(1f))
                } else {
                    MicArea(ui, controller, now, modifier = Modifier.weight(1f))
                }
                BottomRow(ui, controller, onSwitchKeyboard)
            }
        }
    }
}

@Composable
private fun TopRow(ui: KeyboardUi, onChoose: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box {
            TextButton(onClick = { open = true }, enabled = ui.phase == Phase.IDLE) {
                val label = ui.profile?.let {
                    val by = if (it.source == ProfileChoiceSource.CHIP) "" else " · " + stringResource(R.string.kb_profile_auto)
                    stringResource(R.string.kb_profile_chip, it.name) + by
                } ?: stringResource(R.string.kb_profile_none)
                Text(label)
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.kb_profile_by_app)) },
                    onClick = {
                        open = false
                        onChoose(null)
                    },
                )
                for (p in ui.profiles) {
                    DropdownMenuItem(
                        text = { Text(p.name) },
                        onClick = {
                            open = false
                            onChoose(p.id)
                        },
                    )
                }
            }
        }
        Spacer(Modifier.weight(1f))
        ui.sendTo?.let {
            val label = if (it.cloud) stringResource(R.string.kb_send_cloud, dev.talkloft.android.ui.vendorName(it.label)) else it.label
            Text(label, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(end = 8.dp))
        }
        if (ui.incognito) {
            Text(stringResource(R.string.kb_incognito), style = MaterialTheme.typography.labelMedium)
        }
    }
}

@Composable
private fun NoticeLine(
    ui: KeyboardUi,
    controller: KeyboardController,
    onOpenApp: () -> Unit,
    onOpenHistory: () -> Unit,
    onOpenNetworkSettings: () -> Unit,
) {
    val pending = ui.pending
    // 대기 화면의 까닭(권한·STT 없음·연결 없음)은 「입력하지 못한 받아쓰기」 줄에 자리를 내준다 — 그 줄은 한 번만 보이고, 까닭은
    // 마이크가 흐린 것으로도 남는다.
    val notice = ui.notice ?: (if (ui.passwordField) Notice.PASSWORD else null) ?: ui.unready.takeIf { pending == null }
    when {
        notice != null -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.testTag(NOTICE_LINE)) {
            Text(
                stringResource(noticeText(notice)),
                style = MaterialTheme.typography.bodyMedium,
                // 알림(넣지 못함·권한 등)은 화면을 보지 않는 사람에게도 나타날 때 읽힌다.
                modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
            )
            if (notice.openApp) TextButton(onClick = onOpenApp) { Text(stringResource(R.string.kb_open_app)) }
            if (notice.openNetwork) TextButton(onClick = onOpenNetworkSettings) { Text(stringResource(R.string.kb_open_settings)) }
        }
        pending != null -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.testTag(NOTICE_LINE)) {
            Text(
                stringResource(R.string.kb_pending_title),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f),
            )
            if (pending.sameField) {
                TextButton(onClick = controller::insertPending) { Text(stringResource(R.string.kb_pending_insert)) }
            } else {
                TextButton(onClick = onOpenHistory) { Text(stringResource(R.string.kb_pending_history)) }
            }
            TextButton(onClick = controller::dismissPending) { Text(stringResource(R.string.kb_pending_dismiss)) }
        }
        else -> Spacer(Modifier.height(40.dp).testTag(NOTICE_LINE))
    }
}

@Composable
private fun MicArea(ui: KeyboardUi, controller: KeyboardController, now: () -> Long, modifier: Modifier) {
    val micLabel = stringResource(R.string.kb_mic)
    // 화면 읽기의 클릭은 짧은 탭이다(`micClick`). 처리 중의 클릭은 「아직 처리하고 있어요」 알림이라 동작 이름을 붙이지 않는다.
    val micAction = when {
        ui.phase == Phase.IDLE -> stringResource(R.string.kb_mic_start)
        ui.phase.recording && ui.handsFree -> stringResource(R.string.kb_mic_stop)
        else -> null
    }
    val look = micLook(ui)
    // 녹음·처리·받아쓸 수 없음은 모양으로만 보이므로 화면 읽기에는 상태 설명으로 준다. 비밀번호 칸은 꺼진 단추가 이미 말한다.
    val lookName = when (look) {
        MicLook.RECORDING -> stringResource(R.string.kb_mic_state_recording)
        MicLook.PROCESSING -> stringResource(R.string.kb_mic_state_processing)
        MicLook.UNAVAILABLE -> if (ui.passwordField) null else stringResource(R.string.kb_mic_state_unavailable)
        MicLook.READY -> null
    }
    val colors = MaterialTheme.colorScheme
    val (fill, glyph) = when (look) {
        MicLook.READY -> colors.primary to colors.onPrimary
        MicLook.RECORDING -> colors.tertiary to colors.onTertiary
        MicLook.PROCESSING -> colors.secondaryContainer to colors.onSecondaryContainer
        MicLook.UNAVAILABLE -> colors.surfaceVariant to colors.onSurfaceVariant.copy(alpha = 0.38f)
    }
    // 음량 고리는 원 바깥에, 원과 다른 색 역할로 그린다 — 원 안쪽에 같은 색으로 그리면 원에 묻힌다. 소리가 없어도 가장 얇은 고리를
    // 남긴다(고리가 사라지면 듣지 않는 것으로 읽힌다). 가장 두꺼울 때 [RING_MAX] 다.
    val ringColor = colors.primary
    val ring = if (look == MicLook.RECORDING) RING_MIN + (RING_MAX - RING_MIN) * ui.level.coerceIn(0f, 1f) else 0.dp
    Column(modifier = modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        val disabled = ui.passwordField
        // 단추 자리는 원과 그 둘레의 고리 몫([RING_MAX])을 합친 정사각형이고, 원은 그 안에 고리 몫만큼 들여 그린다 — 고리가 단추
        // 자리 밖으로 나가지 않으므로 위 알림 줄(녹음 중에도 「입력하지 못한 받아쓰기」 줄은 남는다)과 아래 상태 글을 덮지 않는다.
        // 패널 높이(260 dp)는 D-75 몫이라 남은 높이에 맞춰 단추 자리가 줄어든다(원은 최대 [MIC_SIZE]). 손가락·화면 읽기는 원 위에
        // 덮은 층이 받아 고리 몫까지 포함한 자리 전체가 단추다 — 원이 줄어도 터치 영역은 원보다 크다.
        Box(contentAlignment = Alignment.Center, modifier = Modifier.weight(1f).fillMaxWidth()) {
            Box(
                modifier = Modifier
                    .sizeIn(maxWidth = MIC_SIZE + RING_MAX * 2, maxHeight = MIC_SIZE + RING_MAX * 2)
                    .aspectRatio(1f, matchHeightConstraintsFirst = true),
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .padding(RING_MAX)
                        .fillMaxSize()
                        .testTag(MIC_CIRCLE)
                        .drawBehind {
                            if (ring > 0.dp) {
                                val width = ring.toPx()
                                drawCircle(ringColor, radius = size.minDimension / 2 + width / 2, style = Stroke(width))
                            }
                        }
                        .clip(CircleShape)
                        .background(fill),
                ) {
                    MicGlyph(look, glyph, Modifier.fillMaxSize(0.42f))
                }
                Box(
                    modifier = Modifier
                        .matchParentSize()
                        .clearAndSetSemantics {
                            role = Role.Button
                            contentDescription = micLabel
                            micLookKey = look
                            lookName?.let { stateDescription = it }
                            if (disabled) {
                                disabled()
                            } else {
                                onClick(micAction) {
                                    controller.micClick()
                                    true
                                }
                            }
                        }
                        .pointerInput(disabled) {
                            if (disabled) return@pointerInput
                            awaitEachGesture {
                                awaitFirstDown()
                                controller.micDown()
                                waitForUpOrCancellation()
                                controller.micUp()
                            }
                        },
                )
            }
        }
        val status = statusText(ui, now)
        // 지난 시간은 매초 바뀌므로 읽을 이름에서 뺀다 — 넣으면 정중한 라이브 영역이 매초 다시 읽힌다. 쉬는 때의 안내 글은
        // 받아쓰기가 끝날 때마다 읽히지 않게 라이브 영역에서 뺀다.
        val statusName = if (ui.phase == Phase.LISTENING) stringResource(R.string.kb_state_listening_name) else status
        Text(
            text = status,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.padding(top = 2.dp).clearAndSetSemantics {
                testTag = "kb_status"
                contentDescription = statusName
                if (ui.phase != Phase.IDLE) liveRegion = LiveRegionMode.Polite
            },
        )
    }
}

/** 마이크 단추의 모양. 상태마다 아이콘과 색 역할이 다르다. */
enum class MicLook { READY, RECORDING, PROCESSING, UNAVAILABLE }

/** 시험이 마이크 모양을 읽는 시맨틱 칸. 화면 읽기는 이것이 아니라 상태 설명을 읽는다. */
val MicLookKey = SemanticsPropertyKey<MicLook>("MicLook")
private var SemanticsPropertyReceiver.micLookKey by MicLookKey

private fun micLook(ui: KeyboardUi): MicLook = when {
    ui.phase.recording -> MicLook.RECORDING
    ui.phase.processing -> MicLook.PROCESSING
    ui.passwordField || ui.unready != null -> MicLook.UNAVAILABLE
    else -> MicLook.READY
}

/**
 * 마이크 단추 안의 그림: 마이크(준비), 둥근 네모(녹음 중 — 누르면 멈춘다), 점 셋(처리 중), 사선 그은 마이크(받아쓸 수 없음).
 * 색 하나로만 그려 테마의 색 역할을 그대로 따른다(이모지는 색을 바꿀 수 없다).
 */
@Composable
private fun MicGlyph(look: MicLook, color: Color, modifier: Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val line = w * 0.09f
        fun mic() {
            val bodyW = w * 0.36f
            drawRoundRect(
                color,
                topLeft = Offset((w - bodyW) / 2, h * 0.06f),
                size = Size(bodyW, h * 0.52f),
                cornerRadius = CornerRadius(bodyW / 2),
            )
            val cupW = w * 0.6f
            drawArc(
                color,
                startAngle = 0f,
                sweepAngle = 180f,
                useCenter = false,
                topLeft = Offset((w - cupW) / 2, h * 0.2f),
                size = Size(cupW, h * 0.56f),
                style = Stroke(line, cap = StrokeCap.Round),
            )
            drawLine(color, Offset(w / 2, h * 0.76f), Offset(w / 2, h * 0.92f), line, StrokeCap.Round)
        }
        when (look) {
            MicLook.READY -> mic()
            MicLook.UNAVAILABLE -> {
                mic()
                drawLine(color, Offset(w * 0.12f, h * 0.08f), Offset(w * 0.88f, h * 0.92f), line, StrokeCap.Round)
            }
            MicLook.RECORDING -> {
                val side = w * 0.56f
                drawRoundRect(color, Offset((w - side) / 2, (h - side) / 2), Size(side, side), CornerRadius(w * 0.1f))
            }
            MicLook.PROCESSING -> for (i in -1..1) {
                drawCircle(color, radius = w * 0.08f, center = Offset(w / 2 + i * w * 0.28f, h / 2))
            }
        }
    }
}

/** 알림 줄의 시험 태그(음량 고리와의 자리를 잰다). */
private const val NOTICE_LINE = "kb_notice_line"

/** 마이크 원(고리 몫을 뺀 안쪽)의 시험 태그. 화면 읽기에는 보이지 않는다(내용이 없는 노드). */
internal const val MIC_CIRCLE = "kb_mic_circle"

/** 마이크 원의 가장 큰 지름. 자리가 모자라면 줄어든다. */
private val MIC_SIZE = 76.dp

/** 음량 고리의 두께: 소리가 없을 때와 가장 클 때. 원 바깥으로 그리므로 원 위·아래에 [RING_MAX] 만큼 비워 둔다. */
private val RING_MIN = 3.dp
internal val RING_MAX = 8.dp

/**
 * 미리보기 띠(D-75 사용자 결정 3): 마이크 자리에 결과를 문장 조각으로 보인다. 조각을 누르면 정리본 ↔ 원문(사전 치환까지)을
 * 오가고, 되돌린 조각은 밑줄 대신 「원문」 표시를 붙인다(색만으로 뜻을 전하지 않는다). 단추는 「넣기」·「버리기」 둘.
 * 글자 고치기는 없다 — 이 키보드에는 띠 안의 편집 칸에 글자를 넣을 키가 없다.
 */
@Composable
private fun PreviewStrip(preview: PreviewUi, controller: KeyboardController, modifier: Modifier) {
    Column(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
        ) {
            preview.segments.forEachIndexed { index, segment ->
                PreviewSegmentRow(segment, onToggle = { controller.previewToggle(index) })
            }
        }
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            TextButton(onClick = controller::previewDiscard) { Text(stringResource(R.string.kb_preview_discard)) }
            Button(onClick = controller::previewInsert) { Text(stringResource(R.string.kb_preview_insert)) }
        }
    }
}

/**
 * 띠의 조각 한 줄. 되돌릴 수 있는 조각만 누를 수 있고, 그 동작은 `clickable` 이라 TalkBack 의 두 번 탭으로도 오간다 —
 * 동작 이름은 `onClickLabel`(「정리한 문장과 말한 그대로를 오가기」)로 붙이고, 조각 글은 `contentDescription` 으로 덮지 않아 그대로 읽힌다.
 */
@Composable
internal fun PreviewSegmentRow(segment: PreviewSegment, onToggle: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(
                if (segment.reverted) {
                    MaterialTheme.colorScheme.secondaryContainer
                } else {
                    MaterialTheme.colorScheme.surfaceVariant
                },
            )
            // 되돌릴 수 없는 조각은 클릭 동작 자체를 두지 않는다(`enabled = false` 는 꺼진 단추로 읽힌다).
            .then(
                if (segment.revertible) {
                    Modifier.clickable(
                        onClickLabel = stringResource(R.string.kb_preview_toggle),
                        role = Role.Button,
                        onClick = onToggle,
                    )
                } else {
                    Modifier
                },
            )
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Text(segment.text.expose(), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        when {
            segment.reverted -> Text(stringResource(R.string.kb_preview_original), style = MaterialTheme.typography.labelSmall)
            segment.marked -> Text(stringResource(R.string.kb_preview_changed), style = MaterialTheme.typography.labelSmall)
        }
    }
}

@Composable
private fun statusText(ui: KeyboardUi, now: () -> Long): String {
    var tick by remember { mutableLongStateOf(0L) }
    val since = ui.recordingSince
    LaunchedEffect(since, ui.phase) {
        while (since != null && ui.phase == Phase.LISTENING) {
            tick = now() - since
            delay(500)
        }
    }
    return when (ui.phase) {
        Phase.IDLE -> stringResource(R.string.kb_idle_hint)
        Phase.STARTING -> stringResource(R.string.kb_state_starting)
        Phase.LISTENING -> {
            val s = tick / 1000
            stringResource(R.string.kb_state_listening, "%d:%02d".format(s / 60, s % 60))
        }
        Phase.TRANSCRIBING -> stringResource(R.string.kb_state_transcribing)
        Phase.CLEANING -> stringResource(R.string.kb_state_cleaning)
        Phase.WARMING -> stringResource(R.string.kb_state_warming)
    }
}

@Composable
private fun BottomRow(ui: KeyboardUi, controller: KeyboardController, onSwitchKeyboard: () -> Unit) {
    val scope = rememberCoroutineScope()
    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Key(stringResource(R.string.kb_switch), stringResource(R.string.kb_switch_name), onClick = onSwitchKeyboard)
        Key(
            stringResource(R.string.kb_space),
            stringResource(R.string.kb_space),
            onClick = controller::space,
            modifier = Modifier.weight(1f),
        )
        // 지우기는 길게 누르면 0.4초 뒤 60 ms 마다 반복한다. 화면 읽기의 클릭은 한 글자다.
        Key(stringResource(R.string.kb_backspace), stringResource(R.string.kb_backspace_name), onClick = controller::backspace) {
            detectTapGestures(onPress = {
                val repeat = scope.launch {
                    controller.backspace()
                    delay(400)
                    while (true) {
                        controller.backspace()
                        delay(60)
                    }
                }
                tryAwaitRelease()
                repeat.cancel()
            })
        }
        // 띠가 열린 동안 ↵ 는 「넣기」라(D-85) 화면 읽기에도 그 이름으로 읽힌다.
        val enterName = stringResource(if (ui.preview != null) R.string.kb_preview_insert else R.string.kb_enter_name)
        Key(stringResource(R.string.kb_enter), enterName, onClick = controller::enter)
        if (ui.phase.recording) {
            Key(stringResource(R.string.kb_cancel), stringResource(R.string.kb_cancel_name), onClick = controller::cancel)
        }
    }
}

/**
 * 아래 줄 키 하나. [name] 은 화면 읽기가 읽는 이름이다(⌫·↵ 같은 기호 대신). 손가락 동작은 [gestures](기본은 탭)가, 화면 읽기의
 * 클릭은 [onClick] 이 받는다 — `clickable` 을 쓰지 않는 것은 지우기의 길게 누르기 반복과 탭 판정을 그대로 두기 위해서다.
 */
@Composable
private fun Key(
    label: String,
    name: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    gestures: suspend PointerInputScope.() -> Unit = { detectTapGestures(onTap = { onClick() }) },
) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .padding(3.dp)
            .height(44.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            // 손가락과 화면 읽기가 닿는 자리는 보이는 키 전체다. 글자 둘레 여백(아래 padding)보다 뒤에 두면 좌우 12 dp 씩
            // 눌리지 않는 띠가 생긴다.
            .clearAndSetSemantics {
                role = Role.Button
                contentDescription = name
                onClick {
                    onClick()
                    true
                }
            }
            .pointerInput(onClick) { gestures() }
            .padding(horizontal = 12.dp),
    ) { Text(label) }
}

@StringRes
fun noticeText(notice: Notice): Int = when (notice) {
    Notice.PASSWORD -> R.string.kb_notice_password
    Notice.MIC_PERMISSION -> R.string.kb_notice_mic_permission
    Notice.CORE_UNAVAILABLE -> R.string.kb_notice_core
    Notice.NO_STT -> R.string.kb_notice_no_stt
    Notice.NO_LOCAL_STT -> R.string.kb_notice_no_local_stt
    Notice.OFFLINE -> R.string.kb_notice_offline
    Notice.VAD_FAILED -> R.string.kb_notice_vad_failed
    Notice.BUSY -> R.string.kb_notice_busy
    Notice.MIC_FAILED -> R.string.kb_notice_mic_failed
    Notice.EMPTY -> R.string.kb_notice_empty
    Notice.STT_TIMEOUT -> R.string.kb_notice_stt_timeout
    Notice.STT_UNAVAILABLE -> R.string.kb_notice_stt_unavailable
    Notice.STT_AUTH -> R.string.kb_notice_stt_auth
    Notice.STT_FAILED -> R.string.kb_notice_stt_failed
    Notice.RELAY_UNREACHABLE -> R.string.kb_notice_relay_unreachable
    Notice.FAILED -> R.string.kb_notice_failed
    Notice.INSERT_FAILED -> R.string.kb_notice_insert_failed
}
