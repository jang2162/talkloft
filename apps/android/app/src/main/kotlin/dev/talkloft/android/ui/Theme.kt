package dev.talkloft.android.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/**
 * 앱과 키보드가 함께 쓰는 색(D-90). 로고 색(밝은 #2DC2E0, 기본 #0083A3, 짙은 #005F7A)에서 나온 강조색과 그쪽으로 살짝 기운
 * 중립색이다. 로고 기본색은 흰 글자와 4.40:1 이라 `primary` 는 데스크톱의 `--accent` 와 같은 조금 짙은 색이다.
 *
 * `tertiary` 는 녹음 중 마이크에만 쓰는 상태 색이라 강조색과 다른 색조로 둔다. `error` 는 Material 기본값 그대로다.
 * 대비는 `ThemeTest` 가 잰다.
 */
val TalkloftColors = lightColorScheme(
    primary = Color(0xFF00708C),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFB8EAF8),
    onPrimaryContainer = Color(0xFF004C62),
    inversePrimary = Color(0xFF2DC2E0),
    secondary = Color(0xFF4A626C),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFCDE7F1),
    onSecondaryContainer = Color(0xFF324A54),
    tertiary = Color(0xFF7D5260),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFFFD8E4),
    onTertiaryContainer = Color(0xFF633B48),
    background = Color(0xFFF6FAFC),
    onBackground = Color(0xFF171C1F),
    surface = Color(0xFFF6FAFC),
    onSurface = Color(0xFF171C1F),
    surfaceVariant = Color(0xFFDBE4E8),
    onSurfaceVariant = Color(0xFF40484C),
    surfaceTint = Color(0xFF00708C),
    inverseSurface = Color(0xFF2C3134),
    inverseOnSurface = Color(0xFFEDF1F4),
    outline = Color(0xFF70787D),
    outlineVariant = Color(0xFFBFC8CC),
    surfaceBright = Color(0xFFF6FAFC),
    surfaceDim = Color(0xFFD6DBDD),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFF0F4F7),
    surfaceContainer = Color(0xFFEAEFF1),
    surfaceContainerHigh = Color(0xFFE4E9EC),
    surfaceContainerHighest = Color(0xFFE1E7EA),
)

@Composable
fun TalkloftTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = TalkloftColors, content = content)
}
