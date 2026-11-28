package dev.talkloft.android

import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.xmlpull.v1.XmlPullParser

/**
 * 합친 매니페스트(의존 라이브러리의 매니페스트까지 합친 것)가 D-75 「개인정보」의 권한 목록·백업 끔과 같은지 본다.
 * 라이브러리를 더하면 그 라이브러리가 권한을 몰래 더할 수 있다(예: WorkManager 는 WAKE_LOCK·
 * RECEIVE_BOOT_COMPLETED·FOREGROUND_SERVICE 를 더한다) — 그때 이 시험이 걸리고, 사람이 목록을 고칠지
 * `tools:node="remove"` 로 뺄지 정한다(android.md 「매니페스트」).
 */
@RunWith(AndroidJUnit4::class)
class ManifestTest {
    private val context = ApplicationProvider.getApplicationContext<TalkloftApp>()

    @Test
    fun requestedPermissionsAreExactlyTheD75List() {
        val info = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS)
        val requested = info.requestedPermissions.orEmpty().toSortedSet()
        val expected = sortedSetOf(
            "android.permission.RECORD_AUDIO",
            "android.permission.INTERNET",
            "android.permission.ACCESS_NETWORK_STATE",
            "android.permission.CAMERA",
            "android.permission.VIBRATE",
            // WorkManager(SyncWorker, D-75 작업 E): 작업 중 깨움, 재부팅 뒤 주기 작업 다시 걸기. FOREGROUND_SERVICE 는 매니페스트가 뺀다.
            "android.permission.WAKE_LOCK",
            "android.permission.RECEIVE_BOOT_COMPLETED",
            // AndroidX core 가 동적 리시버 보호용으로 앱 자신의 서명 권한을 더한다. 다른 앱에 주는 권한이 아니다.
            "dev.talkloft.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION",
        )
        assertEquals(expected, requested)
    }

    @Test
    fun backupIsOff() {
        assertEquals(0, context.applicationInfo.flags and ApplicationInfo.FLAG_ALLOW_BACKUP)
    }

    @Test
    fun dataExtractionRulesExcludeEveryDomainFromBothCloudAndTransfer() {
        val domains = listOf(
            "root", "file", "database", "sharedpref", "external",
            "device_root", "device_file", "device_database", "device_sharedpref",
        )
        val excluded = mutableMapOf<String, MutableList<String>>()
        val includes = mutableListOf<String>()
        var section: String? = null
        val parser = context.resources.getXml(R.xml.data_extraction_rules)
        while (parser.next() != XmlPullParser.END_DOCUMENT) {
            if (parser.eventType != XmlPullParser.START_TAG) continue
            when (parser.name) {
                "cloud-backup", "device-transfer" -> section = parser.name
                "exclude" -> {
                    assertEquals(".", parser.getAttributeValue(null, "path"))
                    excluded.getOrPut(section!!) { mutableListOf() } += parser.getAttributeValue(null, "domain")
                }
                "include" -> includes += parser.getAttributeValue(null, "domain")
            }
        }
        assertTrue("include 가 있으면 그 영역은 나간다: $includes", includes.isEmpty())
        assertEquals(domains.sorted(), excluded["cloud-backup"]?.sorted())
        assertEquals(domains.sorted(), excluded["device-transfer"]?.sorted())
    }

    /** D-75 작업 B: 받아쓰기 키보드는 시스템만 묶을 수 있고(BIND_INPUT_METHOD), 설정 화면은 런처 화면이 겸한다. */
    @Test
    fun theKeyboardIsAnInputMethodBoundOnlyByTheSystem() {
        val intent = android.content.Intent("android.view.InputMethod").setPackage(context.packageName)
        val services = context.packageManager.queryIntentServices(intent, PackageManager.GET_META_DATA)
        val service = services.single().serviceInfo
        assertEquals("dev.talkloft.android.ime.TalkloftInputMethodService", service.name)
        assertEquals("android.permission.BIND_INPUT_METHOD", service.permission)
        var settings: String? = null
        val parser = context.resources.getXml(R.xml.method)
        while (parser.next() != XmlPullParser.END_DOCUMENT) {
            if (parser.eventType == XmlPullParser.START_TAG && parser.name == "input-method") {
                settings = parser.getAttributeValue("http://schemas.android.com/apk/res/android", "settingsActivity")
            }
        }
        assertEquals(MainActivity::class.java.name, settings)
    }

    @Test
    fun launcherActivityIsMainActivity() {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
        assertEquals(MainActivity::class.java.name, launch?.component?.className)
    }
}
