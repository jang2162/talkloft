package dev.talkloft.android

import android.content.Context
import java.io.File
import java.io.FileNotFoundException

/**
 * Silero VAD 모델(APK 자산 `silero_vad_v4.onnx`)을 `noBackupFilesDir/talkloft/models/` 에 풀어 경로를 돌려준다(D-72 작업 C:
 * 「Silero 자산 → set_vad_model」). 이미 같은 크기의 파일이 있으면 그대로 쓴다. 자산이 없는 빌드(`talkloft.rust=false`)는
 * `null` 이다. 모델은 오디오가 아니다 — 디스크에 두어도 규칙 4 에 걸리지 않는다.
 */
object VadModel {
    const val ASSET = "silero_vad_v4.onnx"

    /** models.md 의 크기. sha256 은 빌드가 확인했다(app/build.gradle.kts `SileroAssetTask`). */
    const val SIZE = 1_807_522L

    fun install(context: Context): String? {
        val target = File(context.noBackupFilesDir, "talkloft/models/$ASSET")
        if (target.isFile && target.length() == SIZE) return target.path
        val input = try {
            context.assets.open(ASSET)
        } catch (e: FileNotFoundException) {
            return null
        }
        target.parentFile?.mkdirs()
        val temp = File(target.parentFile, "$ASSET.tmp")
        input.use { from -> temp.outputStream().use { from.copyTo(it) } }
        if (temp.length() != SIZE || !temp.renameTo(target)) {
            temp.delete()
            return null
        }
        return target.path
    }
}
