package dev.talkloft.android.ui

import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.EncodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.BitMatrix
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel

/**
 * QR 읽기·그리기(D-75 사용자 결정 7: ZXing 코어, Google Play 서비스에 기대지 않음). 카메라와 화면을 모르는 순수 조각이라 JVM
 * 에서 시험한다. 동기화 화면(작업 E)도 같은 것을 쓴다. 읽은 글자는 연결 토큰을 담으므로 로그에 넣지 않는다.
 */
class QrDecoder {
    private val reader = MultiFormatReader().apply {
        setHints(
            mapOf(
                DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                DecodeHintType.TRY_HARDER to true,
            ),
        )
    }

    /** 밝기 평면(YUV 의 Y, 한 바이트 한 화소) 하나에서 QR 하나를 읽는다. 없으면 `null`. */
    fun decode(luma: ByteArray, width: Int, height: Int, rowStride: Int = width): String? {
        val source = PlanarYUVLuminanceSource(luma, rowStride, height, 0, 0, width, height, false)
        return try {
            reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
        } catch (_: NotFoundException) {
            null
        } catch (_: com.google.zxing.ReaderException) {
            null
        } finally {
            reader.reset()
        }
    }
}

object QrEncoder {
    /** [text] 의 QR 칸(테두리 4칸 포함). 오류 정정은 M — 화면을 찍을 때의 모아레에 견딘다(D-75 「확인할 것」). */
    fun encode(text: String, size: Int = 512): BitMatrix = QRCodeWriter().encode(
        text,
        BarcodeFormat.QR_CODE,
        size,
        size,
        mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 4),
    )

    /** 칸을 밝기 평면으로(검정 0, 흰색 255). 시험과 미리보기가 쓴다. */
    fun luma(matrix: BitMatrix): ByteArray = ByteArray(matrix.width * matrix.height) { i ->
        if (matrix[i % matrix.width, i / matrix.width]) 0 else 255.toByte()
    }
}
