package dev.talkloft.android.ui

import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.KeyState
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.SyncHoldView
import dev.talkloft.ffi.SyncStatusView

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

    /** 릴레이 토큰을 받은 서버가 아닌 주소를 쓴다(D-93). 키를 넣는 것이 아니라 다시 연결한다. */
    KEY_OTHER_SERVER(Dest.Relay),

    /** 릴레이 토큰(이나 받은 서버의 기록)을 읽지 못했다. 다시 연결한다. */
    KEY_TOKEN_UNREADABLE(Dest.Relay),

    /** 키 이름이 앱이 쓰는 자리다(D-94). */
    KEY_NAME_RESERVED(Dest.Stt),
    RELAY_UNREACHABLE(Dest.Relay),

    /** 동기화에 할 일(해제된 기기, 판이 다름, 키가 없거나 다른 기기가 바꿈, 하루 넘게 실패 — host `needs_attention`). */
    SYNC_ATTENTION(Dest.Sync),

    /** 동기화 몫의 보류(더 새 판, 열지 못함, 이 기기 검증에 걸림). 키가 바뀐 보류는 [SYNC_ATTENTION] 이 보인다. */
    SYNC_HELD(Dest.Sync),

    /** 동기화로 받은 받아쓰기 언어가 이 기기에 없는 가져온 팩을 가리켜 사전 몫이 보류됐다(D-76 「동기화」). */
    LANGUAGE_PACK_MISSING(Dest.Sync),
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
    /** 동기화 상태(설정 DB 만 읽은 것). 읽지 못했으면 `null` — 동기화 줄을 보이지 않는다. */
    val sync: SyncStatusView? = null,
    /** 통합 처리 릴레이의 연결 확인이 낸 키 까닭([RELAY_KEY_CODES] 가운데 하나). */
    val relayKeyCode: String? = null,
)

/** 「키 없음」과 가르는 까닭: 연결 확인의 코드, 키 상태, 준비 상태 줄. */
private val KEY_PROBLEMS = listOf(
    Triple("token_other_server", KeyState.OTHER_SERVER, ReadinessItem.KEY_OTHER_SERVER),
    Triple("token_unreadable", KeyState.TOKEN_UNREADABLE, ReadinessItem.KEY_TOKEN_UNREADABLE),
    Triple("secret_name_reserved", KeyState.RESERVED, ReadinessItem.KEY_NAME_RESERVED),
)

val RELAY_KEY_CODES: Set<String> = KEY_PROBLEMS.map { it.first }.toSet()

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
    for ((code, state, item) in KEY_PROBLEMS) {
        if (input.relayKeyCode == code || input.keys.any { it.state == state }) add(item)
    }
    if (input.relayReachable == false) add(ReadinessItem.RELAY_UNREACHABLE)
    val sync = input.sync?.takeIf { it.connection != null } ?: return@buildList
    if (sync.needsAttention) add(ReadinessItem.SYNC_ATTENTION)
    val held = sync.scopes.mapNotNull { it.held }.filter { it !is SyncHoldView.KeyVersion }
    val packs = held.any { it is SyncHoldView.Rejected && it.missingLanguagePacks.isNotEmpty() }
    if (held.any { !(it is SyncHoldView.Rejected && it.missingLanguagePacks.isNotEmpty() && it.messages.isEmpty()) }) {
        add(ReadinessItem.SYNC_HELD)
    }
    if (packs) add(ReadinessItem.LANGUAGE_PACK_MISSING)
}
