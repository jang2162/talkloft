package dev.talkloft.android.sync

import dev.talkloft.android.bridge.PreviewDraft
import dev.talkloft.android.bridge.Talkloft
import dev.talkloft.ffi.InsertResult
import dev.talkloft.ffi.PreviewResult
import dev.talkloft.ffi.ReplacementInput
import dev.talkloft.ffi.SettingValue
import dev.talkloft.ffi.SettingsWriteResult

/**
 * 동기화되는 몫을 바꾸는 쓰기가 성공하면 [onChange] 를 부르는 파사드(D-72 「변경 5초 뒤」). 화면·IME 는 이것을 받으므로
 * 어느 화면에서 바꿨든 5초 뒤 동기화가 한 번 돈다([SyncScheduler.changed]). 실패한 쓰기는 알리지 않는다.
 *
 * 몫: 프로필·사전(받아쓰기 언어 포함), 그리고 기록 몫(D-71 작업 D)을 켰을 때의 기록 — 받아쓰기 결과 알림·고치기·지우기.
 * 기기 설정·API 키는 동기화하지 않으므로 알리지 않는다. 알려도 올릴 것이 없으면 Rust 가 서버에 묻지 않는다(`CHANGED`).
 */
class SyncNotifyingTalkloft(private val inner: Talkloft, private val onChange: () -> Unit) : Talkloft by inner {
    private inline fun <T> notifying(block: () -> T): T = block().also { onChange() }

    override suspend fun addTerm(term: String): SettingsWriteResult = notifying { inner.addTerm(term) }
    override suspend fun removeTerm(term: String): SettingsWriteResult = notifying { inner.removeTerm(term) }
    override suspend fun putReplacement(replacement: ReplacementInput): SettingsWriteResult =
        notifying { inner.putReplacement(replacement) }
    override suspend fun removeReplacement(pattern: String): SettingsWriteResult = notifying { inner.removeReplacement(pattern) }
    override suspend fun setDictationLanguage(primary: String, mixed: List<String>): SettingsWriteResult =
        notifying { inner.setDictationLanguage(primary, mixed) }

    override suspend fun addProfile(id: String, name: String?): SettingsWriteResult = notifying { inner.addProfile(id, name) }
    override suspend fun removeProfile(id: String): SettingsWriteResult = notifying { inner.removeProfile(id) }
    override suspend fun setProfileKey(id: String, keyPath: String, value: SettingValue): SettingsWriteResult =
        notifying { inner.setProfileKey(id, keyPath, value) }
    override suspend fun removeProfileKey(id: String, keyPath: String): SettingsWriteResult =
        notifying { inner.removeProfileKey(id, keyPath) }
    override suspend fun setDefaultProfile(id: String?): SettingsWriteResult = notifying { inner.setDefaultProfile(id) }

    override suspend fun reportInsert(utteranceId: String, result: InsertResult): Boolean =
        notifying { inner.reportInsert(utteranceId, result) }
    override suspend fun reportPreview(utteranceId: String, draft: PreviewDraft, result: PreviewResult, previewMs: Long): Boolean =
        notifying { inner.reportPreview(utteranceId, draft, result, previewMs) }
    override suspend fun deleteHistory(utteranceId: String): Boolean = notifying { inner.deleteHistory(utteranceId) }
    override suspend fun saveCorrection(utteranceId: String, text: CharSequence): Boolean =
        notifying { inner.saveCorrection(utteranceId, text) }

    override fun toString(): String = "SyncNotifyingTalkloft"
}
