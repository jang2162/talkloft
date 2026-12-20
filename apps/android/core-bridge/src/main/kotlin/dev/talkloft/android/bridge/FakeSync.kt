package dev.talkloft.android.bridge

import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.FirstSyncScopeView
import dev.talkloft.ffi.FirstSyncView
import dev.talkloft.ffi.SyncConnectionView
import dev.talkloft.ffi.SyncDeviceView
import dev.talkloft.ffi.SyncDevicesView
import dev.talkloft.ffi.SyncErrorView
import dev.talkloft.ffi.SyncHoldView
import dev.talkloft.ffi.SyncRotateView
import dev.talkloft.ffi.SyncRunView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncScopeCount
import dev.talkloft.ffi.SyncScopeView
import dev.talkloft.ffi.SyncStatusView
import dev.talkloft.ffi.SyncTrigger
import dev.talkloft.ffi.SyncUnlockView
import dev.talkloft.ffi.TalkloftException

/**
 * [FakeTalkloft] 의 동기화(D-75 작업 E). 네트워크가 없으므로 서버는 대본이다: [serverRows]·[held]·[devices]·[failWith].
 *
 * 화면이 기대는 겉면 계약은 실제와 같게 둔다(괄호는 Rust 출처): 입력 모양의 거절 `bad_invite`·`bad_link_code`·
 * `bad_recovery_link`·`insecure_http`(sync link.rs `parse_invite_link`·`check_server_url`), 이미 연결 `already_connected`,
 * 연결 전 `not_connected`(연결 전 상태는 몫 목록이 빔), 첫 동기화 고르기를 기다리는 동안과 겹친 때·변경 뒤 올릴 것 없음·
 * IME·설정 화면 1분 간격의 [syncOn] `null`(ffi sync.rs `should_run`), 짧은 복구 암호문구 `recovery`(12자, sync key.rs), 기록 몫은 처음에
 * 꺼짐(sync scope.rs), 연결 끊기가 키를 지움. 연결 코드·암호문구는 받은 뒤 남기지 않는다(`lastPassphraseChars` 만).
 */
class FakeSync internal constructor(private val deviceId: () -> String) {
    /** 지금 시각(밀리초). IME 1분 간격 시험이 바꾼다. */
    var clock: () -> Long = System::currentTimeMillis

    /** 서버에 이미 있는 행 수(첫 동기화 미리보기). 0 이면 첫 기기다. */
    var serverRows = 0

    /** 다음 동기화가 보류할 몫(대본). */
    val held = linkedMapOf<SyncScope, SyncHoldView>()

    /** 기기 목록의 다른 기기(대본). 이 기기는 늘 붙는다. */
    val devices = mutableListOf<SyncDeviceView>()

    /** 다음 서버 요청 한 번이 낼 오류 코드(`unreachable` 등). 낸 뒤 비운다. */
    var failWith: String? = null

    /** 지금까지 서버에 물은 수(시험이 [syncOn] 이 물었는지 본다). */
    var serverCalls = 0
        private set

    /** 마지막으로 받은 복구 암호문구의 글자 수(값은 남기지 않는다). */
    var lastPassphraseChars: Int? = null
        private set

    /** 마지막 연결 코드 글자(시험이 QR·복사를 맞춘다). */
    var lastLinkCode: String? = null
        private set

    private var server: String? = null
    private var keyVersion: UInt? = null
    private var hasKey = false
    private var recovery = false
    private var firstPending = false
    private var running = false
    private var pending = 0
    private var lastSynced: Long? = null
    private var lastError: SyncErrorView? = null
    private var lastAttempt: Long? = null
    private val scopes = linkedMapOf(
        SyncScope.PROFILES to true,
        SyncScope.DICTIONARY to true,
        SyncScope.PROMPTS to true,
        SyncScope.HISTORY to false,
    )

    val connected: Boolean get() = server != null

    internal val serverUrl: String? get() = server

    /** 이 서버에 쓸 릴레이가 있는가(대본, D-91 `/v1/info`). */
    var hasRelay = false

    /** 동기화 몫이 바뀌었다(가짜 파사드의 쓰기가 부른다). 연결했고 그 몫이 켜져 있으면 올릴 것이 하나 는다. */
    internal fun changed(scope: SyncScope) {
        if (connected && scopes[scope] == true && scope !in held) pending++
    }

    fun status(): SyncStatusView {
        val connection = server?.let { SyncConnectionView(it, deviceId()) }
        return SyncStatusView(
            connection = connection,
            lastSyncedAtMs = if (connected) lastSynced else null,
            pending = if (connected) pending.toUInt() else 0u,
            scopes = if (!connected) emptyList() else scopes.map { (s, on) -> SyncScopeView(s, on, held[s]) },
            lastError = if (connected) lastError else null,
            overwritten = emptyList(),
            running = running,
            needsAttention = connected && (!hasKey || lastError?.problem in ATTENTION ||
                held.values.any { it is SyncHoldView.KeyVersion }),
            keyVersion = if (hasKey) keyVersion else null,
            needsKey = connected && !hasKey,
            rotating = false,
            firstPending = connected && firstPending,
        )
    }

    // ffi sync.rs `sync_connect`: 앞뒤 공백을 떼고, 연결 코드면 코드로, 아니면 초대 링크로.
    fun connect(input: CharSequence): SyncStatusView {
        val text = input.toString().trim()
        val url = if (text.startsWith(SYNC_LINK_CODE_PREFIX)) {
            if (!LINK_CODE.matches(text)) throw sync("bad_link_code")
            text.substringAfter("server=").substringBefore('&')
        } else {
            INVITE.matchEntire(text)?.groupValues?.get(1) ?: throw sync("bad_invite")
        }
        checkServer(url)
        if (connected) throw sync("already_connected")
        call()
        server = url
        hasKey = true
        keyVersion = 1u
        firstPending = true
        lastError = null
        return status()
    }

    fun connectRecovery(link: CharSequence, passphrase: CharSequence): SyncStatusView {
        val url = RECOVER.matchEntire(link.toString().trim())?.groupValues?.get(1) ?: throw sync("bad_recovery_link")
        checkServer(url)
        if (connected) throw sync("already_connected")
        call()
        server = url
        hasKey = false
        keyVersion = null
        unlock(passphrase)
        firstPending = true
        return status()
    }

    fun leaveFlow(): Boolean = firstPending.also { firstPending = false }

    fun previewFirst(): FirstSyncView {
        requireConnected()
        call()
        val counts = { s: SyncScope -> FirstSyncScopeView(s, serverRows.toUInt(), 0u, 0u) }
        val on = scopes.filterValues { it }.keys
        return FirstSyncView(serverRows.toUInt(), on.map(counts), on.map(counts), languageHideAtRisk = false)
    }

    fun first(@Suppress("UNUSED_PARAMETER") mode: FirstSyncMode): SyncRunView = run().also { firstPending = false }

    fun runNow(): SyncRunView = run().also { firstPending = false }

    fun on(trigger: SyncTrigger): SyncRunView? {
        if (!connected || firstPending || running) return null
        val since = lastAttempt?.let { clock() - it }
        val go = when (trigger) {
            SyncTrigger.CHANGED -> pending > 0
            SyncTrigger.KEYBOARD, SyncTrigger.SETTINGS_OPENED -> since == null || since >= KEYBOARD_INTERVAL_MS
            SyncTrigger.PERIODIC -> true
        }
        if (!go) return null
        lastAttempt = clock()
        return run()
    }

    fun setScope(scope: SyncScope, enabled: Boolean): SyncStatusView {
        requireConnected()
        scopes[scope] = enabled
        return status()
    }

    fun setRecovery(passphrase: CharSequence) {
        requireConnected()
        val chars = syncPassphraseLength(passphrase)
        lastPassphraseChars = chars
        if (chars < SYNC_MIN_PASSPHRASE_CHARS) throw sync("recovery")
        call()
        recovery = true
    }

    fun linkCode(): SyncLinkCode {
        requireConnected()
        call()
        val code = "${SYNC_LINK_CODE_PREFIX}1?server=$server&token=FAKELINKTOKEN&key=1.FAKEKEY"
        lastLinkCode = code
        return SyncLinkCode(FakeDictatedText(code), clock() + 600_000)
    }

    fun deviceList(): SyncDevicesView {
        requireConnected()
        call()
        val me = SyncDeviceView(deviceId(), "Fake device", 0, clock(), thisDevice = true)
        return SyncDevicesView(listOf(me) + devices, revokedSinceKeyChange = revoked.toUInt())
    }

    private var revoked = 0

    fun revoke(id: String) {
        requireConnected()
        call()
        if (devices.removeAll { it.deviceId == id }) revoked++
    }

    fun rotate(passphrase: CharSequence?): SyncRotateView {
        requireConnected()
        if (passphrase != null) {
            lastPassphraseChars = syncPassphraseLength(passphrase)
            if (lastPassphraseChars!! < SYNC_MIN_PASSPHRASE_CHARS) throw sync("recovery")
        }
        call()
        keyVersion = (keyVersion ?: 1u) + 1u
        recovery = passphrase != null
        revoked = 0
        return SyncRotateView(keyVersion!!, recovery, syncProblem = null, status = status())
    }

    fun recoverKey(passphrase: CharSequence): SyncUnlockView {
        requireConnected()
        val fresh = !hasKey
        unlock(passphrase)
        if (fresh) firstPending = true
        held.entries.removeAll { it.value is SyncHoldView.KeyVersion }
        return SyncUnlockView(fresh, status())
    }

    fun disconnect(): Boolean {
        val reached = connected && failWith == null
        failWith = null
        server = null
        hasKey = false
        keyVersion = null
        firstPending = false
        pending = 0
        lastSynced = null
        lastError = null
        return reached
    }

    /** 맞는 복구 암호문구(가짜 서버의 복구본). 이것과 같은 글자 수가 아니면 `wrong_passphrase`. */
    var recoveryPassphraseChars = 0

    private fun unlock(passphrase: CharSequence) {
        val chars = syncPassphraseLength(passphrase)
        lastPassphraseChars = chars
        call()
        if (recoveryPassphraseChars == 0) throw sync("no_recovery_key")
        if (chars != recoveryPassphraseChars) throw sync("wrong_passphrase")
        hasKey = true
        keyVersion = 1u
    }

    private fun run(): SyncRunView {
        requireConnected()
        if (!hasKey) throw sync("missing_secret")
        running = true
        try {
            call()
        } catch (e: TalkloftException.Sync) {
            lastError = SyncErrorView(e.code, lastError?.sinceMs ?: clock())
            throw e
        } finally {
            running = false
        }
        pending = 0
        lastSynced = clock()
        lastError = null
        val heldNow = held.keys.toList()
        return SyncRunView(applied = emptyList<SyncScopeCount>(), overwritten = emptyList(), held = heldNow, rewound = false, gaveUp = false, status = status())
    }

    private fun call() {
        serverCalls++
        failWith?.let {
            failWith = null
            throw sync(it)
        }
    }

    private fun requireConnected() {
        if (!connected) throw sync("not_connected")
    }

    // sync link.rs `check_server_url`: https, 또는 루프백·사설망(Tailscale 100.64/10 포함)·localhost 의 http.
    private fun checkServer(url: String) {
        val m = URL.matchEntire(url) ?: throw sync("bad_server_url")
        val (scheme, host) = m.destructured
        if (scheme == "https") return
        val private = host.equals("localhost", ignoreCase = true) || PRIVATE_V4.any { it.matches(host) }
        if (!private) throw sync("insecure_http")
    }

    private fun sync(code: String) = TalkloftException.Sync(code)

    companion object {
        /** ffi sync.rs `KEYBOARD_INTERVAL`. */
        const val KEYBOARD_INTERVAL_MS = 60_000L
        private val ATTENTION = setOf("unauthorized", "protocol", "missing_secret", "stale_key", "key_conflict")
        private val INVITE = Regex("^(https?://[^/?#]+(?:/[^?#]*)?)/invite/[A-Za-z0-9_-]+$")
        private val RECOVER = Regex("^(https?://[^/?#]+(?:/[^?#]*)?)/recover/[A-Za-z0-9_-]+$")
        private val LINK_CODE = Regex("^talkloft-sync:1\\?server=[^&]+&token=[A-Za-z0-9_-]+&key=\\d+\\.[A-Za-z0-9_-]+$")
        private val URL = Regex("^(https?)://([^/:?#]+)(?::\\d+)?(?:/.*)?$")
        private val PRIVATE_V4 = listOf(
            Regex("^127\\.\\d+\\.\\d+\\.\\d+$"),
            Regex("^10\\.\\d+\\.\\d+\\.\\d+$"),
            Regex("^192\\.168\\.\\d+\\.\\d+$"),
            Regex("^172\\.(1[6-9]|2\\d|3[01])\\.\\d+\\.\\d+$"),
            Regex("^100\\.(6[4-9]|[7-9]\\d|1[01]\\d|12[0-7])\\.\\d+\\.\\d+$"),
        )
    }
}
