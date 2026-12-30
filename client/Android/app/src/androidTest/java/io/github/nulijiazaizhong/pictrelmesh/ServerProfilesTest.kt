package io.github.nulijiazaizhong.pictrelmesh

import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import androidx.lifecycle.ViewModelProvider
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.nio.file.Files

@RunWith(AndroidJUnit4::class)
class ServerProfilesTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    @Test
    fun saveSwitchDeleteReload() {
        val dir = Files.createTempDirectory(context.cacheDir.toPath(), "profiles").toFile()
        val isolated = object : ContextWrapper(context) {
            override fun getNoBackupFilesDir() = dir
        }
        try {
            val store = ServerProfiles(isolated)
            fun reload() = ServerProfiles(isolated).load()
            assertEquals(Profiles(emptyList(), -1), reload())
            val first = ServerProfile("Home", "home.example", "A".repeat(43) + "=", null)
            val second = first.copy(name = "备用", host = "192.0.2.1:1",
                webOrigin = "https://web.example:8443", preferP2p = false)
            dir.resolve("profiles.json").writeText(
                """{"selected":0,"profiles":[{"name":"Home","host":"home.example","key":"${first.key}"}]}"""
            )
            assertEquals(first.copy(preferP2p = false), reload().current)
            assertTrue(first.preferP2p)
            assertTrue(store.save(Profiles(listOf(first.copy(name = " Home ", key = first.key.trimEnd('='))), 0)))
            assertEquals(Profiles(listOf(first), 0), reload())
            val both = Profiles(listOf(first, second), 1)
            assertTrue(store.save(both))
            assertEquals(both, reload())
            assertTrue(store.save(both.copy(selected = 0)))
            assertEquals(0, reload().selected)
            val edited = Profiles(listOf(first.copy(host = "new.example"), second), 0)
            assertTrue(store.save(edited))
            assertEquals(edited, reload())
            for (bad in listOf(second.copy(name = " home "), second.copy(name = " "),
                second.copy(key = "#".repeat(44)), second.copy(key = "AAAA"))) {
                assertFalse(store.save(Profiles(listOf(first, bad), 1)))
            }
            assertFalse(store.save(both.copy(selected = 2)))
            assertFalse(store.save(Profiles(emptyList(), 0)))
            assertTrue(dir.resolve("profiles.json.tmp").mkdir())
            assertFalse(store.save(both))
            assertEquals(edited, reload())
            dir.resolve("profiles.json.tmp").delete()
            assertTrue(store.save(Profiles(listOf(second), 0)))
            assertEquals(Profiles(listOf(second), 0), reload())
            assertTrue(store.save(Profiles()))
            assertEquals(Profiles(emptyList(), -1), reload())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun deliversRoomOnceOnLaunchAndNewIntent() {
        val share = Intent(Intent.ACTION_SEND).setType("text/plain").setPackage(context.packageName)
            .putExtra(Intent.EXTRA_TEXT, "https://watch.example/room/012345678")
        ActivityScenario.launch<MainActivity>(share).use { scenario ->
            scenario.onActivity { activity ->
                val model = ViewModelProvider(activity)[ViewerModel::class.java]
                assertEquals(Room("012345678", "https://watch.example"), model.state.value.link)
                model.dismissLink()
                assertNull(model.state.value.link)
            }
            scenario.recreate()
            scenario.onActivity { activity ->
                val model = ViewModelProvider(activity)[ViewerModel::class.java]
                assertNull(model.state.value.link)
                val view = Intent(Intent.ACTION_VIEW, Uri.parse("https://other.example:8443/room/123456789"))
                instrumentation.callActivityOnNewIntent(activity, view)
                assertEquals(Room("123456789", "https://other.example:8443"), model.state.value.link)
                model.dismissLink()
                instrumentation.callActivityOnNewIntent(activity, Intent(share).setType("text/html"))
                assertNull(model.state.value.link)
            }
        }
    }
}
