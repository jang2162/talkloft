package dev.talkloft.android.ui

import androidx.annotation.StringRes
import dev.talkloft.android.R
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.RelayUseView
import dev.talkloft.ffi.TalkloftException

/** 문구 자원과 인자. 문구는 코드로 고른다(D-72 「오류」, D-70: Rust 는 문장을 넘기지 않는다). */
class Message(@StringRes val resId: Int, vararg val args: Any) {
    override fun toString(): String = "Message($resId)"
}

/** 화면의 쓰기·읽기 실패 → 문구. 거절 코드와 칸(`keyPath`)으로 고른다. */
fun errorMessage(error: Throwable): Message = when (error) {
    is FormError -> Message(
        when (error.problem) {
            FormProblem.BASE_URL_REQUIRED -> R.string.err_base_url_required
            FormProblem.MODEL_REQUIRED -> R.string.err_model_required
            FormProblem.KEY_REQUIRED -> R.string.err_key_required
            FormProblem.TIMEOUT_INVALID -> R.string.err_timeout_invalid
        },
    )
    is TalkloftException.Config -> when (error.code) {
        "relay_uri_scheme", "relay_uri_version", "relay_uri_token", "relay_uri_address" -> Message(R.string.err_relay_uri)
        "relay_uri_newer" -> Message(R.string.err_relay_uri_newer)
        "relay_id" -> Message(R.string.err_relay_id)
        "unknown_relay" -> Message(R.string.err_unknown_relay)
        "token_other_server" -> Message(R.string.err_token_other_server)
        "token_unreadable" -> Message(R.string.err_token_unreadable)
        "secret_name_reserved" -> Message(R.string.err_secret_name_reserved)
        "empty_key" -> Message(R.string.err_empty_key)
        "empty_key_name" -> Message(R.string.err_empty_key)
        "empty_text" -> Message(R.string.err_empty_text)
        "no_utterance" -> Message(R.string.err_no_utterance)
        "no_profile" -> Message(R.string.err_no_profile)
        "profile_exists" -> Message(R.string.err_profile_exists)
        "desktop_only" -> Message(R.string.err_desktop_only, error.keyPath)
        "invalid" -> if (error.keyPath.endsWith(".base_url")) {
            Message(R.string.err_invalid_address)
        } else {
            Message(R.string.err_invalid, error.keyPath)
        }
        else -> Message(R.string.err_config, error.code)
    }
    is TalkloftException.Sync -> syncProblemMessage(error.code)
    is TalkloftException.RelayKeyRequired ->
        Message(R.string.err_relay_key_required, error.providers.joinToString(", "))
    is TalkloftException.RelayUnfinished -> Message(
        if (error.code == "relay_not_applied") R.string.err_relay_not_applied else R.string.err_relay_token_not_stored,
    )
    is TalkloftException.Auth -> Message(R.string.err_auth)
    is TalkloftException.Network -> networkMessage(error.kind)
    is TalkloftException.Storage -> Message(R.string.err_storage, error.code)
    else -> Message(R.string.err_unknown)
}

/** 화면에 함께 알리는 문구들. */
class Notice(val lines: List<Message>, val error: Boolean)

/** 적용하지 못한 까닭(구성 오류 코드). 모르는 코드면 적지 않는다. */
private fun relayReason(code: String?): Int? = when (code) {
    "unknown_llm_provider" -> R.string.relay_reason_unknown_llm_provider
    "llm_provider" -> R.string.relay_reason_llm_provider
    "unknown_remote_stt" -> R.string.relay_reason_unknown_remote_stt
    "remote_stt" -> R.string.relay_reason_remote_stt
    else -> null
}

/** 릴레이 연결 실패: 할 일, 그리고 설정이 바뀐 뒤의 실패면 까닭과 지운 키. */
fun relayFailureMessages(error: Throwable): List<Message> = buildList {
    add(errorMessage(error))
    if (error is TalkloftException.RelayUnfinished) {
        relayReason(error.reason)?.let { add(Message(it, error.provider.orEmpty())) }
        addAll(keysRemovedMessages(error.keysRemoved))
        if (error.replacedOther) add(Message(R.string.relay_replaced_other))
    }
}

/** 릴레이를 이은 뒤 알릴 것: 지운 키, 바꾼 옛 릴레이의 기기 해제 부탁. */
fun relayUsedMessages(view: RelayUseView): List<Message> = buildList {
    addAll(keysRemovedMessages(view.keysRemoved))
    if (view.replacedOther) add(Message(R.string.relay_replaced_other))
}

internal fun keylessMessages(providers: List<String>): List<Message> =
    if (providers.isEmpty()) emptyList() else listOf(Message(R.string.sync_disconnect_keys_removed, providers.joinToString(", ")))

/** 동기화 끊기가 끝났거나 릴레이 뒤에 실패한 결과의 문구. `RelayBlocked` 는 알림이 아니라 빈 목록이다. */
fun syncDisconnectMessages(result: SyncDisconnectView, force: Boolean): List<Message> = when (result) {
    is SyncDisconnectView.Disconnected -> buildList {
        add(Message(if (result.revoked) R.string.sync_disconnect_done else R.string.sync_disconnect_done_not_revoked))
        addAll(keylessMessages(result.keylessProviders))
        if (force) add(Message(R.string.sync_disconnect_token_may_remain))
    }
    is SyncDisconnectView.SyncFailed -> buildList {
        add(syncProblemMessage(result.code))
        if (result.relays.isNotEmpty()) {
            add(Message(R.string.sync_disconnect_sync_failed, result.relays.joinToString(", ")))
        }
        addAll(keylessMessages(result.keylessProviders))
    }
    is SyncDisconnectView.RelayBlocked -> emptyList()
}

private fun keysRemovedMessages(keys: List<String>): List<Message> =
    if (keys.isEmpty()) emptyList() else listOf(Message(R.string.relay_keys_removed, keys.joinToString(", ")))

/** 연결 확인(릴레이)의 `Network(kind)` → 문구. */
fun networkMessage(kind: String): Message = Message(
    when (kind) {
        "connect" -> R.string.net_connect
        "timeout" -> R.string.net_timeout
        "unauthorized" -> R.string.net_unauthorized
        "invalid_address" -> R.string.err_invalid_address
        else -> R.string.net_other
    },
)

/** 원격 STT 연결 확인 코드(host `stt_check_code`) → 문구. */
fun sttCheckMessage(code: String, status: Int?): Message = when (code) {
    "connected" -> Message(R.string.check_connected)
    "auth_failed" -> Message(R.string.check_auth_failed)
    "not_found" -> Message(R.string.check_not_found)
    "server_error" -> Message(R.string.check_server_error, status ?: 0)
    "connect_failed" -> Message(R.string.check_connect_failed)
    "timed_out" -> Message(R.string.check_timed_out)
    "malformed_response" -> Message(R.string.check_malformed)
    "missing_key" -> Message(R.string.check_missing_key)
    "token_other_server" -> Message(R.string.err_token_other_server)
    "token_unreadable" -> Message(R.string.err_token_unreadable)
    "secret_name_reserved" -> Message(R.string.err_secret_name_reserved)
    "invalid_address" -> Message(R.string.err_invalid_address)
    "not_configured" -> Message(R.string.check_not_configured)
    else -> Message(R.string.err_unknown)
}

@StringRes
fun readinessText(item: ReadinessItem): Int = when (item) {
    ReadinessItem.KEYBOARD_OFF -> R.string.ready_keyboard_off
    ReadinessItem.MIC_PERMISSION -> R.string.ready_mic
    ReadinessItem.NO_STT -> R.string.ready_no_stt
    ReadinessItem.STT_KEY_MISSING -> R.string.ready_stt_key
    ReadinessItem.KEY_UNREADABLE -> R.string.ready_key_unreadable
    ReadinessItem.KEY_OTHER_SERVER -> R.string.err_token_other_server
    ReadinessItem.KEY_TOKEN_UNREADABLE -> R.string.err_token_unreadable
    ReadinessItem.KEY_NAME_RESERVED,
    ReadinessItem.KEY_NAME_RESERVED_LLM,
    ReadinessItem.KEY_NAME_RESERVED_RELAY,
    -> R.string.err_secret_name_reserved
    ReadinessItem.RELAY_UNREACHABLE -> R.string.ready_relay_unreachable
    ReadinessItem.SYNC_ATTENTION -> R.string.ready_sync_attention
    ReadinessItem.SYNC_HELD -> R.string.ready_sync_held
    ReadinessItem.LANGUAGE_PACK_MISSING -> R.string.ready_language_pack_missing
}

/** 기록 상태(storage.md `utterance.status`) → 문구. */
@StringRes
fun historyStatusText(status: String): Int = when (status) {
    "inserted" -> R.string.hist_status_inserted
    "insert_unconfirmed" -> R.string.hist_status_unconfirmed
    "insert_failed" -> R.string.hist_status_insert_failed
    "cancelled" -> R.string.hist_status_cancelled
    "empty" -> R.string.hist_status_empty
    else -> R.string.hist_status_failed
}
