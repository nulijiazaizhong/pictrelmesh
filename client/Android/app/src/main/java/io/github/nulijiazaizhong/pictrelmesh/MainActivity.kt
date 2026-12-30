package io.github.nulijiazaizhong.pictrelmesh

import android.content.Intent
import android.content.pm.ActivityInfo
import androidx.compose.runtime.LaunchedEffect
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle

class MainActivity : ComponentActivity() {
    private val model by viewModels<ViewerModel>()

    private fun receiveRoom(intent: Intent) {
        val room = when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString?.let(::parseRoom)?.takeIf { it.origin != null }
            Intent.ACTION_SEND -> if (intent.type == "text/plain") {
                intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.let(::parseRoom)
            } else null
            else -> null
        }
        if (room != null) model.receive(room)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receiveRoom(intent)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) receiveRoom(intent)
        enableEdgeToEdge()
        setContent {
            val state by model.state.collectAsStateWithLifecycle()
            BackHandler(state.phase != Phase.Home || state.servers || state.link != null) {
                when {
                    state.fullscreen -> model.fullscreen(false)
                    state.phase != Phase.Home -> model.leave()
                    state.servers -> model.showServers(false)
                    else -> model.dismissLink()
                }
            }
            val light = state.phase in listOf(Phase.Home, Phase.Connecting, Phase.Waiting) &&
                !(state.dark ?: isSystemInDarkTheme())
            LaunchedEffect(state.fullscreen) {
                val bars = WindowCompat.getInsetsController(window, window.decorView)
                if (state.fullscreen) {
                    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    bars.hide(WindowInsetsCompat.Type.systemBars())
                    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                } else {
                    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
                    bars.show(WindowInsetsCompat.Type.systemBars())
                    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                }
            }
            SideEffect {
                val bars = WindowCompat.getInsetsController(window, window.decorView)
                bars.isAppearanceLightStatusBars = light
                bars.isAppearanceLightNavigationBars = light
            }
            ViewerApp(state, model)
        }
    }

    override fun onStart() {
        super.onStart()
        model.foreground(true)
    }

    override fun onStop() {
        model.foreground(false)
        super.onStop()
    }
}
