package dev.talkloft.android.bridge

import android.content.Context
import java.io.File

/**
 * 앱 데이터의 자리(D-72 「저장소」). 모두 `noBackupFilesDir` 아래다 — `filesDir` 는 자동 백업으로 Google 계정에
 * 올라가고, `device_id` 가 새 휴대폰으로 복원되면 두 기기가 같은 기기 ID 를 갖는다.
 */
class TalkloftPaths(root: File) {
    /** Rust 가 여는 데이터 폴더(설정 DB·기록 DB·`device_id`). 모양은 데스크톱과 같다. */
    val dataDir: File = File(root, "talkloft/data")

    /** Keystore 키로 감싼 비밀 파일([FileSecretStore]). */
    val secretsDir: File = File(root, "talkloft/secrets")

    companion object {
        fun of(context: Context): TalkloftPaths = TalkloftPaths(context.noBackupFilesDir)
    }
}
