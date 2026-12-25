package dev.talkloft.android.bridge

import dev.talkloft.ffi.SyncRelayOfferView
import dev.talkloft.ffi.SyncDisconnectView
import dev.talkloft.ffi.RelayUseView
import dev.talkloft.ffi.ApiKeyDeleted
import dev.talkloft.ffi.ApiKeyView
import dev.talkloft.ffi.DeviceSettingsView
import dev.talkloft.ffi.DictionaryView
import dev.talkloft.ffi.ProfileView
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult
import dev.talkloft.ffi.StartupView
import dev.talkloft.ffi.HistoryItemView
import dev.talkloft.ffi.LanguageSettingsView
import dev.talkloft.ffi.SttCheckView
import dev.talkloft.ffi.SttDisclosureView
import dev.talkloft.ffi.DictationSession
import dev.talkloft.ffi.DictationStart
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PipelineDisclosureView
import dev.talkloft.ffi.PipelineSettingsView
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.RelayCheckView
import dev.talkloft.ffi.PreviewDraft as FfiPreviewDraft
import dev.talkloft.ffi.ProfileChoiceView
import dev.talkloft.ffi.SensitiveText
import dev.talkloft.ffi.SessionListener
import dev.talkloft.ffi.SessionState
import dev.talkloft.ffi.TalkloftCore
import dev.talkloft.ffi.needsLeadingSpace as ffiNeedsLeadingSpace
import dev.talkloft.ffi.FirstSyncMode
import dev.talkloft.ffi.FirstSyncView
import dev.talkloft.ffi.SyncDevicesView
import dev.talkloft.ffi.SyncRotateView
import dev.talkloft.ffi.SyncSharedRelays
import dev.talkloft.ffi.SyncRunView
import dev.talkloft.ffi.SyncScope
import dev.talkloft.ffi.SyncStatusView
import dev.talkloft.ffi.SyncTrigger
import dev.talkloft.ffi.SyncUnlockView

/** 생성 바인딩의 [TalkloftCore] 를 그대로 부르는 실제 파사드. 여는 것은 [TalkloftLoader] 다. */
class RealTalkloft internal constructor(private val core: TalkloftCore) : Talkloft {
    override fun deviceId(): String = core.deviceId()
    override fun startup(): StartupView = core.startup()
    override fun profiles(): List<ProfileView> = core.profiles()
    override fun dictionary(): DictionaryView = core.dictionary()
    override fun deviceSettings(): DeviceSettingsView = core.deviceSettings()

    override suspend fun apiKeys(): List<ApiKeyView> = core.apiKeys()
    override suspend fun setApiKey(name: String, value: String): SettingsWriteResult = core.setApiKey(name, value)
    override suspend fun deleteApiKey(name: String): ApiKeyDeleted = core.deleteApiKey(name)

    override suspend fun setSetting(keyPath: String, value: SettingValue): SettingsWriteResult =
        core.setSetting(keyPath, value)
    override suspend fun removeSetting(keyPath: String): SettingsWriteResult = core.removeSetting(keyPath)

    override suspend fun addTerm(term: String): SettingsWriteResult = core.addTerm(term)
    override suspend fun removeTerm(term: String): SettingsWriteResult = core.removeTerm(term)
    override suspend fun putReplacement(replacement: ReplacementInput): SettingsWriteResult =
        core.putReplacement(replacement)
    override suspend fun removeReplacement(pattern: String): SettingsWriteResult = core.removeReplacement(pattern)

    override suspend fun addProfile(id: String, name: String?): SettingsWriteResult = core.addProfile(id, name)
    override suspend fun removeProfile(id: String): SettingsWriteResult = core.removeProfile(id)
    override suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue): SettingsWriteResult =
        core.setProfileKey(id, keyPath, value)
    override suspend fun removeProfileKey(id: String, keyPath: String): SettingsWriteResult =
        core.removeProfileKey(id, keyPath)
    override suspend fun setDefaultProfile(id: String?): SettingsWriteResult = core.setDefaultProfile(id)

    override fun setVadModel(path: String?) = core.setVadModel(path)

    override fun chooseProfile(appPackage: String?, profileId: String?): ProfileChoiceView? =
        core.chooseProfile(appPackage, profileId)

    override suspend fun startDictation(request: DictationRequest, listener: DictationListener): Dictation {
        val selection = request.selection?.let { SensitiveText(it.toString()) }
        try {
            val start = DictationStart(
                appPackage = request.appPackage,
                profileId = request.profileId,
                selection = selection,
                recordHistory = request.recordHistory,
            )
            return RealDictation(core.startDictation(start, ListenerAdapter(listener)))
        } finally {
            // Rust 가 세션을 시작할 때 맥락으로 옮겨 담았다. Kotlin 쪽 핸들은 바로 놓는다.
            selection?.close()
        }
    }

    override suspend fun reportInsert(utteranceId: String, result: InsertResult): Boolean =
        core.reportInsert(utteranceId, result)

    override fun needsLeadingSpace(beforeCursor: String?, text: DictatedText): Boolean =
        withSensitive(text) { ffiNeedsLeadingSpace(beforeCursor, it) }

    override suspend fun reportPreview(
        utteranceId: String,
        draft: PreviewDraft,
        result: PreviewResult,
        previewMs: Long,
    ): Boolean {
        require(draft is RealPreviewDraft) { "draft from another facade" }
        return core.reportPreview(utteranceId, draft.inner, result, previewMs.coerceAtLeast(0).toULong())
    }

    override fun previewDraft(output: DictatedText, input: DictatedText): PreviewDraft =
        withSensitive(output) { o -> withSensitive(input) { i -> RealPreviewDraft(FfiPreviewDraft(o, i)) } }

    /** 실제 핸들이면 그대로, 아니면(가짜 글) 잠시 감싸 넘기고 닫는다. */
    private inline fun <T> withSensitive(text: DictatedText, block: (SensitiveText) -> T): T = when (text) {
        is RealDictatedText -> block(text.inner)
        else -> SensitiveText(text.expose()).use(block)
    }

    override fun pipelineSettings(): PipelineSettingsView = core.pipelineSettings()
    override suspend fun connectRelay(relayId: String, uri: CharSequence): RelayUseView =
        SensitiveText(uri.toString()).use { core.connectRelay(relayId, it) }
    override suspend fun disconnectRelay(relayId: String): ApiKeyDeleted = core.disconnectRelay(relayId)
    override suspend fun checkRelay(relayId: String): RelayCheckView = core.checkRelay(relayId)
    override fun pipelineDisclosure(profileId: String?, check: RelayCheckView?): PipelineDisclosureView? =
        core.pipelineDisclosure(profileId, check)

    override fun sttDisclosure(profileId: String?): SttDisclosureView? = core.sttDisclosure(profileId)
    override suspend fun checkStt(remote: String?): SttCheckView = core.checkStt(remote)
    override fun languageSettings(): LanguageSettingsView = core.languageSettings()
    override suspend fun setDictationLanguage(primary: String, mixed: List<String>): SettingsWriteResult =
        core.setDictationLanguage(primary, mixed)

    override suspend fun history(limit: Int): List<HistoryEntry> =
        core.history(limit.coerceAtLeast(0).toUInt()).map(::entryOf)

    override suspend fun historyDetail(utteranceId: String): HistoryDetail? = core.historyDetail(utteranceId)?.let { d ->
        HistoryDetail(
            entry = entryOf(d.item),
            rawText = d.rawText?.let(::RealDictatedText),
            replacedText = d.replacedText?.let(::RealDictatedText),
            finalText = d.finalText?.let(::RealDictatedText),
            correctedText = d.correctedText?.let(::RealDictatedText),
            sttProvider = d.sttProvider,
            sttModel = d.sttModel,
            llmProvider = d.llmProvider,
            llmModel = d.llmModel,
            audioMs = d.audioMs,
            latencyMs = d.latencyMs,
        )
    }

    override suspend fun deleteHistory(utteranceId: String): Boolean = core.deleteHistory(utteranceId)

    override suspend fun saveCorrection(utteranceId: String, text: CharSequence): Boolean =
        SensitiveText(text.toString()).use { core.saveCorrection(utteranceId, it) }

    override suspend fun diagnosticsSettings(): List<DiagnosticsFile> =
        core.diagnosticsSettings().map { DiagnosticsFile(it.name, RealDictatedText(it.text)) }

    private fun entryOf(item: HistoryItemView) = HistoryEntry(
        id = item.id,
        createdAtMs = item.createdAtMs,
        appId = item.appId,
        profileId = item.profileId,
        status = item.status,
        text = item.text?.let(::RealDictatedText),
        corrected = item.corrected,
    )

    override fun syncStatus(): SyncStatusView = core.syncStatus()

    // 동기화 키가 든 글자·복구 암호문구는 받자마자 `SensitiveText` 로 감싸 넘기고, 넘긴 뒤 Kotlin 쪽 핸들을 놓는다.
    override suspend fun syncConnect(input: CharSequence): SyncStatusView =
        SensitiveText(input.toString()).use { core.syncConnect(it) }

    override suspend fun syncConnectRecovery(link: CharSequence, passphrase: CharSequence): SyncStatusView =
        SensitiveText(link.toString()).use { l -> SensitiveText(passphrase.toString()).use { p -> core.syncConnectRecovery(l, p) } }

    override fun syncLeaveFlow(): Boolean = core.syncLeaveFlow()
    override suspend fun syncPreviewFirst(): FirstSyncView = core.syncPreviewFirst()
    override suspend fun syncFirst(mode: FirstSyncMode): SyncRunView = core.syncFirst(mode)
    override suspend fun syncNow(): SyncRunView = core.syncNow()
    override suspend fun syncOn(trigger: SyncTrigger): SyncRunView? = core.syncOn(trigger)
    override suspend fun syncSetScope(scope: SyncScope, enabled: Boolean): SyncStatusView = core.syncSetScope(scope, enabled)

    override suspend fun syncSetRecovery(passphrase: CharSequence) =
        SensitiveText(passphrase.toString()).use { core.syncSetRecovery(it) }

    override suspend fun syncLinkCode(): SyncLinkCode {
        val view = core.syncLinkCode()
        return SyncLinkCode(RealDictatedText(view.linkCode), view.expiresAtMs)
    }

    override suspend fun syncDevices(): SyncDevicesView = core.syncDevices()
    override suspend fun syncRevoke(deviceId: String) = core.syncRevoke(deviceId)

    override suspend fun syncRotateKey(passphrase: CharSequence?): SyncRotateView {
        val wrapped = passphrase?.let { SensitiveText(it.toString()) }
        try {
            return core.syncRotateKey(wrapped)
        } finally {
            wrapped?.close()
        }
    }

    override suspend fun syncRecoverKey(passphrase: CharSequence): SyncUnlockView =
        SensitiveText(passphrase.toString()).use { core.syncRecoverKey(it) }

    override suspend fun syncDisconnect(force: Boolean): SyncDisconnectView = core.syncDisconnect(force)
    override suspend fun syncRelayOffer(): SyncRelayOfferView? = core.syncRelayOffer()
    override suspend fun syncUseRelay(relayId: String): RelayUseView = core.syncUseRelay(relayId)
    override suspend fun syncSharedRelays(): SyncSharedRelays = core.syncSharedRelays()

    override suspend fun syncRelayInUse(): Boolean = core.syncRelayInUse()

    override fun close() = core.close()
}

/** 생성 바인딩의 `SensitiveText` 를 감싼 [DictatedText]. */
internal class RealDictatedText(val inner: SensitiveText) : DictatedText {
    override fun expose(): String = inner.expose()
    override fun charLen(): Int = inner.charLen().toInt()
    override fun toString(): String = "DictatedText(chars=${charLen()})"
}

/** 생성 바인딩의 `PreviewDraft` 를 감싼 것. 조각의 글은 [RealDictatedText] 로 건넌다. */
internal class RealPreviewDraft(val inner: FfiPreviewDraft) : PreviewDraft {
    override fun segments(): List<PreviewSegment> = inner.segments().map {
        PreviewSegment(RealDictatedText(it.text), RealDictatedText(it.original), it.reverted, it.revertible, it.marked)
    }

    override fun toggle(index: Int): Boolean = index >= 0 && inner.toggle(index.toUInt())

    override fun text(): DictatedText = RealDictatedText(inner.text())

    override fun editCount(): Int = inner.editCount().toInt()

    override fun close() = inner.close()

    override fun toString(): String = "PreviewDraft"
}

/** ffi 콜백 → 파사드 콜백. 던진 예외는 ffi 가 버리지만(`SessionListenerError`), 여기서 먼저 삼켜 Rust 로 넘기지 않는다. */
private class ListenerAdapter(private val listener: DictationListener) : SessionListener {
    override fun onState(state: SessionState) {
        runCatching { listener.onState(state) }
    }

    override fun onChunkTranscribed(transcribed: UInt) {
        runCatching { listener.onChunkTranscribed(transcribed.toInt()) }
    }

    override fun onLevel(level: Float) {
        runCatching { listener.onLevel(level) }
    }
}

private class RealDictation(private val session: DictationSession) : Dictation {
    override val utteranceId: String = session.utteranceId()

    override fun feed(pcm16le: ByteArray, sampleRate: Int) = session.feed(pcm16le, sampleRate.toUInt())

    override suspend fun finish(): DictationResult {
        val o = session.finish()
        return DictationResult(
            utteranceId = o.utteranceId,
            status = o.status,
            text = o.text?.let(::RealDictatedText),
            profileId = o.profileId,
            insertMode = o.insertMode,
            pressEnter = o.pressEnter,
            sttFailure = o.sttFailure,
            recorded = o.recorded,
            preview = o.preview?.let(::RealPreviewDraft),
            relayOutcome = o.relayOutcome,
            relayLimit = o.relayLimit?.let { RelayLimit(tokens = it.limit == "tokens", resetsAtMs = it.resetsAtMs) },
        )
    }

    override fun cancel() = session.cancel()

    override fun close() = session.close()
}
