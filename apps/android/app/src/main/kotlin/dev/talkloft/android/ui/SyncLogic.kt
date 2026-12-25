package dev.talkloft.android.ui

import androidx.annotation.StringRes
import dev.talkloft.android.R
import dev.talkloft.android.bridge.SYNC_LINK_CODE_PREFIX
import dev.talkloft.android.bridge.SYNC_MIN_PASSPHRASE_CHARS
import dev.talkloft.android.bridge.syncPassphraseLength
import dev.talkloft.ffi.FirstSyncScopeView
import dev.talkloft.ffi.SyncHoldView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncScopeView
import dev.talkloft.ffi.SyncStatusView

// 「동기화」 화면(D-75 작업 E)의 순수 함수. 데스크톱 `syncLogic.ts` 의 Android 꼴이고 `SyncLogicTest` 가 시험한다.

private val INVITE = Regex("^https?://.+/invite/[A-Za-z0-9_-]+$")
private val RECOVER = Regex("^https?://.+/recover/[A-Za-z0-9_-]+$")

/** 붙여 넣거나 읽은 글자가 연결할 수 있는 모양인가(초대 링크 또는 연결 코드). 서버 주소 검사는 Rust 가 한다. */
fun syncConnectInputOk(input: CharSequence): Boolean {
    val t = input.trim()
    return t.startsWith(SYNC_LINK_CODE_PREFIX) || INVITE.matches(t)
}

fun syncRecoveryLinkOk(input: CharSequence): Boolean = RECOVER.matches(input.trim())

fun syncPassphraseOk(text: CharSequence): Boolean = syncPassphraseLength(text) >= SYNC_MIN_PASSPHRASE_CHARS

/** 무엇으로 붙었는가. 초대 링크면 이 기기가 계정을 만든 첫 기기다(복구 암호문구 ③ 을 정한다). */
enum class ConnectOrigin { INVITE, LINK }

fun connectOrigin(input: CharSequence): ConnectOrigin =
    if (input.trim().startsWith(SYNC_LINK_CODE_PREFIX)) ConnectOrigin.LINK else ConnectOrigin.INVITE

/** 연결 흐름(②몫 → ③복구 암호문구 → ④첫 동기화). */
enum class SyncFlow { SCOPES, RECOVERY, FIRST }

/**
 * ② 다음. 복구 암호문구(③)는 계정을 만든 첫 기기만 정한다 — 복구본은 계정에 하나라 연결 코드로 붙은 기기가 정하면 첫 기기의
 * 암호문구를 말없이 바꾼다(데스크톱 `stepAfterScopes`).
 */
fun stepAfterScopes(origin: ConnectOrigin): SyncFlow = if (origin == ConnectOrigin.INVITE) SyncFlow.RECOVERY else SyncFlow.FIRST

/** 이 기기에 맞는 동기화 키가 없는가(D-79): 키가 아예 없음(`MISSING`), 다른 기기가 키를 바꿈(`CHANGED`). */
enum class KeyTrouble { CHANGED, MISSING }

fun keyTrouble(status: SyncStatusView): KeyTrouble? = when {
    status.connection == null -> null
    status.needsKey -> KeyTrouble.MISSING
    status.scopes.any { it.held is SyncHoldView.KeyVersion } -> KeyTrouble.CHANGED
    else -> null
}

@StringRes
fun scopeName(scope: SyncScope): Int = when (scope) {
    SyncScope.PROFILES -> R.string.sync_scope_profiles
    SyncScope.DICTIONARY -> R.string.sync_scope_dictionary
    SyncScope.PROMPTS -> R.string.sync_scope_prompts
    SyncScope.HISTORY -> R.string.sync_scope_history
}

@StringRes
fun scopeHint(scope: SyncScope): Int = when (scope) {
    SyncScope.PROFILES -> R.string.sync_scope_hint_profiles
    SyncScope.DICTIONARY -> R.string.sync_scope_hint_dictionary
    SyncScope.PROMPTS -> R.string.sync_scope_hint_prompts
    SyncScope.HISTORY -> R.string.sync_scope_hint_history
}

/** 보류 한 몫의 문구와 붙일 진단 줄. 없는 언어 팩은 팩 `id` 만 보인다(D-76 작업 F). */
class HeldNote(val message: Message, val details: List<String>)

fun heldNote(scope: SyncScopeView): HeldNote? {
    val held = scope.held ?: return null
    return when (held) {
        is SyncHoldView.NewerSchema -> HeldNote(Message(R.string.sync_held_newer, held.found.toInt(), held.supported.toInt()), emptyList())
        is SyncHoldView.KeyVersion -> HeldNote(Message(R.string.sync_held_key_version), emptyList())
        SyncHoldView.Unreadable -> HeldNote(Message(R.string.sync_held_unreadable), emptyList())
        is SyncHoldView.Rejected -> when {
            // 기록 몫의 거절은 서버에서 가리키는 행이 사라진 때뿐이다(sync.md 「받아쓰기 기록 몫」).
            scope.scope == SyncScope.HISTORY -> HeldNote(Message(R.string.sync_held_history_missing), emptyList())
            held.missingLanguagePacks.isNotEmpty() ->
                HeldNote(Message(R.string.sync_held_missing_packs, held.missingLanguagePacks.joinToString(", ")), held.messages)
            else -> HeldNote(Message(R.string.sync_held_rejected), held.messages)
        }
    }
}

/** 보류 가운데 없는 언어 팩 때문인 것이 있는가(홈 준비 상태). */
fun missingLanguagePacks(status: SyncStatusView): List<String> = status.scopes
    .mapNotNull { it.held as? SyncHoldView.Rejected }
    .flatMap { it.missingLanguagePacks }
    .distinct()

/** 첫 동기화 미리보기 한 몫의 조각들(문구 자원과 수). 바뀌는 것이 없으면 「바뀌는 것 없음」 하나. */
fun firstSyncParts(scope: FirstSyncScopeView): List<Message> {
    val parts = buildList {
        if (scope.fromServer > 0u) add(Message(R.string.sync_line_from_server, scope.fromServer.toInt()))
        if (scope.keptLocal > 0u) add(Message(R.string.sync_line_kept_local, scope.keptLocal.toInt()))
        if (scope.removedLocal > 0u) add(Message(R.string.sync_line_removed_local, scope.removedLocal.toInt()))
    }
    return parts.ifEmpty { listOf(Message(R.string.sync_line_nothing)) }
}

/** 동기화 오류(host `SyncProblem::kind`) → 문구. 모르는 값이면 일반 문구. */
fun syncProblemMessage(code: String): Message = Message(
    when (code) {
        "not_connected" -> R.string.sync_problem_not_connected
        "already_connected" -> R.string.sync_problem_already_connected
        "missing_secret" -> R.string.sync_problem_missing_secret
        "secret" -> R.string.sync_problem_secret
        "bad_invite" -> R.string.sync_problem_bad_invite
        "bad_recovery_link" -> R.string.sync_problem_bad_recovery_link
        "wrong_passphrase" -> R.string.sync_problem_wrong_passphrase
        "no_recovery_key" -> R.string.sync_problem_no_recovery_key
        "recovery_stale" -> R.string.sync_problem_recovery_stale
        "stale_key" -> R.string.sync_problem_stale_key
        "key_conflict" -> R.string.sync_problem_key_conflict
        "rotation_in_progress" -> R.string.sync_problem_rotation_in_progress
        "bad_link_code" -> R.string.sync_problem_bad_link_code
        "insecure_http" -> R.string.sync_problem_insecure_http
        "bad_server_url" -> R.string.sync_problem_bad_server_url
        "unauthorized" -> R.string.sync_problem_unauthorized
        "unreachable" -> R.string.sync_problem_unreachable
        "protocol" -> R.string.sync_problem_protocol
        "invalid_code" -> R.string.sync_problem_invalid_code
        "limit_exceeded" -> R.string.sync_problem_limit_exceeded
        "device_limit_exceeded" -> R.string.sync_problem_device_limit_exceeded
        "rate_limited" -> R.string.sync_problem_rate_limited
        "server" -> R.string.sync_problem_server
        "recovery" -> R.string.sync_problem_recovery
        "store" -> R.string.sync_problem_store
        "history_unavailable" -> R.string.sync_problem_history_unavailable
        else -> R.string.sync_problem_unknown
    },
)
