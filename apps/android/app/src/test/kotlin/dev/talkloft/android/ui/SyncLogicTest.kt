package dev.talkloft.android.ui

import dev.talkloft.android.R
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.FirstSyncScopeView
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.SyncConnectionView
import dev.talkloft.ffi.SyncHoldView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncScopeView
import dev.talkloft.ffi.SyncStatusView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 동기화 화면의 순수 함수(데스크톱 `syncLogic.test.ts` 의 Android 꼴)와 홈 준비 상태의 동기화 줄(D-75 D 가 남긴 것). */
class SyncLogicTest {
    private fun status(
        scopes: List<SyncScopeView> = emptyList(),
        needsAttention: Boolean = false,
        needsKey: Boolean = false,
        connected: Boolean = true,
    ) = SyncStatusView(
        connection = if (connected) SyncConnectionView("https://sync.example.com", "01DEV") else null,
        lastSyncedAtMs = null, pending = 0u, scopes = scopes, lastError = null, overwritten = emptyList(),
        running = false, needsAttention = needsAttention, keyVersion = 1u, needsKey = needsKey, rotating = false,
        firstPending = false,
    )

    private val settings = DeviceSettingsView(
        sttMode = "remote_only", sttRemote = "r", sttLanguage = null, llmChain = emptyList(), uiLanguage = "system",
        llmTimeoutMs = 2000u, sttProviders = listOf(dev.talkloft.ffi.SttProviderView("r", "deepgram", null, null, null, false, false)),
        llmProviders = emptyList(), historyEnabled = true, historyRetentionDays = null,
    )
    private val steps = PipelineSettingsView("steps", null, emptyList())

    private fun ready(sync: SyncStatusView?) = readiness(ReadinessInput(true, true, settings, steps, emptyList(), null, sync))

    @Test
    fun connectInputsAreRecognisedByShape() {
        assertTrue(syncConnectInputOk("  https://sync.example.com/invite/abc_1  "))
        assertTrue(syncConnectInputOk("talkloft-sync:1?anything"))
        assertFalse(syncConnectInputOk("https://sync.example.com/recover/abc"))
        assertTrue(syncRecoveryLinkOk("https://sync.example.com/recover/abc"))
        assertEquals(ConnectOrigin.LINK, connectOrigin(" talkloft-sync:1?x"))
        assertEquals(ConnectOrigin.INVITE, connectOrigin("https://s/invite/x"))
        // 복구 암호문구는 첫 기기만 정한다.
        assertEquals(SyncFlow.RECOVERY, stepAfterScopes(ConnectOrigin.INVITE))
        assertEquals(SyncFlow.FIRST, stepAfterScopes(ConnectOrigin.LINK))
        // 길이는 NFC 뒤 글자 수(분해형 한글도 한 글자).
        assertTrue(syncPassphraseOk("열두글자를넘는긴암호문구입니다"))
        assertFalse(syncPassphraseOk("가".repeat(11)))
    }

    @Test
    fun keyTroubleAndHeldNotes() {
        assertEquals(KeyTrouble.MISSING, keyTrouble(status(needsKey = true)))
        val changed = SyncScopeView(SyncScope.PROFILES, true, SyncHoldView.KeyVersion(2u, 1u))
        assertEquals(KeyTrouble.CHANGED, keyTrouble(status(listOf(changed))))
        assertNull(keyTrouble(status(connected = false, needsKey = true)))
        val packs = SyncScopeView(SyncScope.DICTIONARY, true, SyncHoldView.Rejected(emptyList(), listOf("ja", "zh")))
        assertEquals(R.string.sync_held_missing_packs, heldNote(packs)!!.message.resId)
        val historyRejected = SyncScopeView(SyncScope.HISTORY, true, SyncHoldView.Rejected(listOf("x"), emptyList()))
        assertEquals(R.string.sync_held_history_missing, heldNote(historyRejected)!!.message.resId)
        val rejected = SyncScopeView(SyncScope.PROFILES, true, SyncHoldView.Rejected(listOf("profiles[0].stt.remote: 없는 제공자"), emptyList()))
        assertEquals(listOf("profiles[0].stt.remote: 없는 제공자"), heldNote(rejected)!!.details)
        assertEquals(listOf("ja", "zh"), missingLanguagePacks(status(listOf(packs, rejected))))
    }

    @Test
    fun firstSyncLinesCountEachChange() {
        val parts = firstSyncParts(FirstSyncScopeView(SyncScope.PROFILES, 2u, 0u, 1u)).map { it.resId }
        assertEquals(listOf(R.string.sync_line_from_server, R.string.sync_line_removed_local), parts)
        assertEquals(listOf(R.string.sync_line_nothing), firstSyncParts(FirstSyncScopeView(SyncScope.PROFILES, 0u, 0u, 0u)).map { it.resId })
        assertEquals(R.string.sync_problem_unknown, syncProblemMessage("something_new").resId)
        assertEquals(R.string.sync_problem_limit_exceeded, syncProblemMessage("limit_exceeded").resId)
        assertEquals(R.string.sync_problem_unreachable, syncProblemMessage("unreachable").resId)
    }

    @Test
    fun theHomeShowsSyncTroubleHoldsAndMissingPacks() {
        assertEquals(emptyList<ReadinessItem>(), ready(null))
        assertEquals("연결하지 않았으면 동기화 줄이 없다", emptyList<ReadinessItem>(), ready(status(connected = false, needsAttention = true)))
        assertEquals(listOf(ReadinessItem.SYNC_ATTENTION), ready(status(needsAttention = true)))
        val newer = SyncScopeView(SyncScope.PROFILES, true, SyncHoldView.NewerSchema(3u, 2u))
        assertEquals(listOf(ReadinessItem.SYNC_HELD), ready(status(listOf(newer))))
        // 없는 팩만이면 그 줄 하나, 키가 바뀐 보류는 할 일(SYNC_ATTENTION)로만 보인다.
        val packs = SyncScopeView(SyncScope.DICTIONARY, true, SyncHoldView.Rejected(emptyList(), listOf("ja")))
        assertEquals(listOf(ReadinessItem.LANGUAGE_PACK_MISSING), ready(status(listOf(packs))))
        val key = SyncScopeView(SyncScope.PROMPTS, true, SyncHoldView.KeyVersion(2u, 1u))
        assertEquals(listOf(ReadinessItem.SYNC_ATTENTION), ready(status(listOf(key), needsAttention = true)))
        assertEquals(Dest.Sync, ReadinessItem.LANGUAGE_PACK_MISSING.target)
    }
}
