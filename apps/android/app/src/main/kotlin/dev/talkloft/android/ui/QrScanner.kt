package dev.talkloft.android.ui

import android.Manifest
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import dev.talkloft.android.R
import java.util.concurrent.Executors

/**
 * QR 읽기(D-75 사용자 결정 7). 카메라 권한은 이 부품이 화면에 처음 나올 때만 묻는다. 권한이 없거나 카메라가 없으면 아무것도 그리지
 * 않고 안내 한 줄만 둔다 — 같은 화면의 URI 붙여넣기 칸을 쓰면 된다. 읽은 글자는 한 번만 [onResult] 로 넘기고 로그에 넣지 않는다.
 * 동기화 화면(작업 E)도 이것을 쓴다.
 */
@Composable
fun QrScanner(env: AppEnv, onResult: (String) -> Unit) {
    var granted by remember { mutableStateOf(env.device.cameraGranted()) }
    var asked by remember { mutableStateOf(false) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        asked = true
    }
    LaunchedEffect(Unit) { if (!granted) launcher.launch(Manifest.permission.CAMERA) }
    if (!granted) {
        Hint(stringResource(if (asked) R.string.qr_no_camera else R.string.qr_asking))
        return
    }
    SecureWindow()
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    var done by remember { mutableStateOf(false) }
    val executor = remember { Executors.newSingleThreadExecutor() }
    val decoder = remember { QrDecoder() }
    val preview = remember { PreviewView(context) }
    DisposableEffect(owner) {
        val future = ProcessCameraProvider.getInstance(context)
        var provider: ProcessCameraProvider? = null
        future.addListener({
            val p = runCatching { future.get() }.getOrNull() ?: return@addListener
            provider = p
            val usePreview = Preview.Builder().build().also { it.surfaceProvider = preview.surfaceProvider }
            val analysis = ImageAnalysis.Builder()
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
            analysis.setAnalyzer(executor) { image ->
                image.use {
                    val plane = it.planes[0]
                    val buffer = plane.buffer
                    val bytes = ByteArray(buffer.remaining()).also(buffer::get)
                    val text = decoder.decode(bytes, it.width, it.height, plane.rowStride)
                    if (text != null) {
                        ContextCompat.getMainExecutor(context).execute {
                            if (!done) {
                                done = true
                                onResult(text)
                            }
                        }
                    }
                }
            }
            runCatching {
                p.unbindAll()
                p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, usePreview, analysis)
            }
        }, ContextCompat.getMainExecutor(context))
        onDispose {
            provider?.unbindAll()
            executor.shutdown()
        }
    }
    AndroidView(factory = { preview }, modifier = Modifier.fillMaxWidth().height(280.dp).testTag("qr_preview"))
    Hint(stringResource(R.string.qr_hint))
}

/** QR 그리기(ZXing 인코더). 동기화 화면(작업 E)의 「새 기기 연결용 QR」이 쓴다. 그리는 글은 로그에 넣지 않는다. */
@Composable
fun QrImage(text: String, size: Dp = 240.dp) {
    SecureWindow()
    val bitmap: ImageBitmap = remember(text) {
        val m = QrEncoder.encode(text)
        val pixels = IntArray(m.width * m.height) { i -> if (m[i % m.width, i / m.width]) 0xFF000000.toInt() else -1 }
        android.graphics.Bitmap.createBitmap(pixels, m.width, m.height, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
    }
    Image(bitmap, contentDescription = stringResource(R.string.qr_image), modifier = Modifier.size(size).testTag("qr_image"))
}
