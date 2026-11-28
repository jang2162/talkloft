package dev.talkloft.android.ui

import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.PipelineSettingsView

/**
 * 홈 화면의 준비 상태(D-75 「홈 화면의 준비 상태」, 데스크톱 트레이 「준비 상태」의 자리). 줄마다 누르면 갈 화면이 있다.
 * 순서는 첫 실행 단계 순서와 같다.
 */
enum class ReadinessItem(val target: Dest) {
    KEYBOARD_OFF(Dest.Onboarding),
    MIC_PERMISSION(Dest.Onboarding),
    NO_STT(Dest.Stt),
    STT_KEY_MISSING(Dest.Stt),
    KEY_UNREADABLE(Dest.Stt),
    RELAY_UNREACHABLE(Dest.Relay),
}

/** 준비 상태를 셈하는 데 쓰는 것. 모두 이미 읽은 값이다(네트워크는 [relayReachable] 하나, 홈을 연 때 한 번). */
class ReadinessInput(
    val keyboardEnabled: Boolean,
    val micGranted: Boolean,
    val settings: DeviceSettingsView,
    val pipeline: PipelineSettingsView,
    val keys: List<ApiKeyView>,
    /** 통합 처리 릴레이에 홈을 연 때 닿았는가. 확인하지 않았으면 `null`. */
    val relayReachable: Boolean?,
)

/** 받아쓸 수 있는 STT 가 이 기기 설정에 있는가: 기기 `stt.remote` 의 원격 제공자, 또는 통합 처리 릴레이. */
fun hasStt(settings: DeviceSettingsView, pipeline: PipelineSettingsView): Boolean {
    val remote = settings.sttRemote?.let { id -> settings.sttProviders.any { it.id == id } } == true
    val relay = pipeline.mode == "integrated" && pipeline.relay != null && pipeline.relays.any { it.id == pipeline.relay }
    return remote || relay
}

fun readiness(input: ReadinessInput): List<ReadinessItem> = buildList {
    if (!input.keyboardEnabled) add(ReadinessItem.KEYBOARD_OFF)
    if (!input.micGranted) add(ReadinessItem.MIC_PERMISSION)
    if (!hasStt(input.settings, input.pipeline)) add(ReadinessItem.NO_STT)
    val sttKey = input.settings.sttProviders.firstOrNull { it.id == input.settings.sttRemote }?.keyName
    if (sttKey != null && input.keys.any { it.name == sttKey && it.state == KeyState.MISSING }) add(ReadinessItem.STT_KEY_MISSING)
    if (input.keys.any { it.state == KeyState.UNREADABLE }) add(ReadinessItem.KEY_UNREADABLE)
    if (input.relayReachable == false) add(ReadinessItem.RELAY_UNREACHABLE)
}
