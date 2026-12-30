package io.github.nulijiazaizhong.pictrelmesh.ui.theme

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color

internal val LightColors = lightColorScheme(
    primary = Color(0xFF006B59), onPrimary = Color.White,
    secondary = Color(0xFF006B59), onSecondary = Color.White,
    secondaryContainer = Color(0xFFD5F2E9), onSecondaryContainer = Color(0xFF003A2F),
    tertiary = Color(0xFF8A5A00), tertiaryContainer = Color(0xFFFFE9C4),
    background = Color(0xFFF3F6F5), onBackground = Color(0xFF0F2925),
    surface = Color.White, onSurface = Color(0xFF0F2925),
    surfaceContainer = Color.White, surfaceContainerHigh = Color.White,
    surfaceContainerHighest = Color(0xFFEBF1EF), surfaceContainerLow = Color(0xFFF7FAF9),
    onSurfaceVariant = Color(0xFF4C615C),
    outline = Color(0xFFB3C2BC), outlineVariant = Color(0xFFD6E0DC),
    error = Color(0xFFB42E33), errorContainer = Color(0xFFFBE4E3)
)

internal val DarkColors = darkColorScheme(
    primary = Color(0xFF5FE0B7), onPrimary = Color(0xFF00261D),
    secondary = Color(0xFF5FE0B7), onSecondary = Color(0xFF00261D),
    secondaryContainer = Color(0xFF123A30), onSecondaryContainer = Color(0xFFB6F3DE),
    tertiary = Color(0xFFFFD38F), tertiaryContainer = Color(0xFF3A2A0C),
    background = Color.Black, onBackground = Color(0xFFF2F7F5),
    surface = Color(0xFF0B0D0D), onSurface = Color(0xFFF2F7F5),
    surfaceContainer = Color(0xFF0B0D0D), surfaceContainerHigh = Color(0xFF161A19),
    surfaceContainerHighest = Color(0xFF161A19), surfaceContainerLow = Color(0xFF0F1211),
    onSurfaceVariant = Color(0xFFA9B8B3),
    outline = Color(0xFF3D4643), outlineVariant = Color(0xFF262C2A),
    error = Color(0xFFFF8F8A), errorContainer = Color(0xFF3A1513)
)
