package io.github.nulijiazaizhong.pictrelmesh

import android.content.Intent
import androidx.lifecycle.ViewModelProvider
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test

class ViewerFlowTest {
    @Test fun android17DeclaresLocalNetworkAccess() {
        if (android.os.Build.VERSION.SDK_INT < 37) return
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val info = context.packageManager.getPackageInfo(context.packageName,
            android.content.pm.PackageManager.PackageInfoFlags.of(android.content.pm.PackageManager.GET_PERMISSIONS.toLong()))
        assertTrue(android.Manifest.permission.ACCESS_LOCAL_NETWORK in info.requestedPermissions.orEmpty())
    }

    @Test fun externalLaunchUsesSingleTaskOwner() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val component = android.content.ComponentName(context, MainActivity::class.java)
        val info = context.packageManager.getActivityInfo(component, 0)
        assertEquals(android.content.pm.ActivityInfo.LAUNCH_SINGLE_TASK, info.launchMode)
    }

    @Test fun invalidPasteClearsPreviousTarget() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity {
                val model = ViewModelProvider(it)[ViewerModel::class.java]
                model.input("123456789")
                model.input("https://other.example/room/777")
                assertEquals("", model.state.value.input)
                assertFalse(model.state.value.canJoin)
            }
        }
    }

    @Test fun incomingLinkSurvivesRecreationUntilDismissed() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val intent = Intent(context, MainActivity::class.java).setAction(Intent.ACTION_SEND)
            .setType("text/plain").putExtra(Intent.EXTRA_TEXT, "https://external.example/room/012345678")
        ActivityScenario.launch<MainActivity>(intent).use { scenario ->
            lateinit var first: ViewerModel
            scenario.onActivity { first = ViewModelProvider(it)[ViewerModel::class.java] }
            scenario.recreate()
            scenario.onActivity {
                val model = ViewModelProvider(it)[ViewerModel::class.java]
                assertSame(first, model)
                assertEquals("012345678", model.state.value.input)
                assertEquals("https://external.example", model.state.value.link?.origin)
                assertEquals(Phase.Home, model.state.value.phase)
                assertFalse(model.state.value.canJoin)
                model.dismissLink()
            }
            scenario.recreate()
            scenario.onActivity { assertNull(first.state.value.link) }
        }
    }
}
