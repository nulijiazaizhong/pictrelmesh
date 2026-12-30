package io.github.nulijiazaizhong.pictrelmesh.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

private val shapes = Shapes(
    small = RoundedCornerShape(10.dp),
    medium = RoundedCornerShape(14.dp),
    large = RoundedCornerShape(20.dp)
)

@Composable
fun PictrelMeshTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit
) {
    MaterialTheme(
        colorScheme = if (darkTheme) DarkColors else LightColors,
        typography = Typography,
        shapes = shapes,
        content = content
    )
}

internal object MeshIcons {
    private fun icon(name: String, path: String) = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        .addPath(
            pathData = PathParser().parsePathString(path).toNodes(),
            stroke = SolidColor(Color.Black), strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round
        ).build()

    val Watch = icon("watch", "M5 5h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2V7q0-2 2-2ZM8 21h8M12 18v3M10 9l5 3-5 3z")
    val Server = icon("server", "M5 4h14q2 0 2 2v3q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM5 13h14q2 0 2 2v3q0 2-2 2H5q-2 0-2-2v-3q0-2 2-2ZM7 7.5h.01M7 16.5h.01")
    val Sun = icon("sun", "M8 12a4 4 0 1 0 8 0a4 4 0 1 0-8 0M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6L7 7M17 17l1.4 1.4M5.6 18.4L7 17M17 7l1.4-1.4")
    val Check = icon("check", "M5 12.5l4.5 4.5L19 7")
    val Lock = icon("lock", "M7 11h10q2 0 2 2v5q0 2-2 2H7q-2 0-2-2v-5q0-2 2-2ZM8 11V8a4 4 0 0 1 8 0v3")
    val Edit = icon("edit", "M4 20h4L19 9l-4-4L4 16zM14.5 6.5l3 3")
    val Add = icon("add", "M12 5v14M5 12h14")
    val Pause = icon("pause", "M9 5v14M15 5v14")
    val Exit = icon("exit", "M15 4h4a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-4M10 8l-4 4 4 4M6 12h9")
}
