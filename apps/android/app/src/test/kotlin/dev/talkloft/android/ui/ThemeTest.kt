package dev.talkloft.android.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Assert.assertTrue
import org.junit.Test

/** 색 묶음의 대비(D-90). 글자 4.5:1, 글자가 아닌 것(단추 테두리) 3:1. */
class ThemeTest {
    private val c = TalkloftColors
    private val surfaces = listOf(
        c.surface, c.surfaceContainerLowest, c.surfaceContainerLow, c.surfaceContainer, c.surfaceContainerHigh, c.surfaceContainerHighest,
    )

    @Test
    fun textReadsOnItsBackground() {
        val pairs = listOf(
            c.onPrimary to c.primary,
            c.onPrimaryContainer to c.primaryContainer,
            c.onSecondary to c.secondary,
            c.onSecondaryContainer to c.secondaryContainer,
            c.onTertiary to c.tertiary,
            c.onError to c.error,
            c.onSurfaceVariant to c.surfaceVariant,
            c.inverseOnSurface to c.inverseSurface,
            c.inversePrimary to c.inverseSurface,
        ) + surfaces.flatMap { s -> listOf(c.onSurface to s, c.onSurfaceVariant to s, c.primary to s, c.error to s) }
        pairs.forEach { (fg, bg) -> assertContrast(fg, bg, 4.5f) }
    }

    @Test
    fun outlinesAreVisible() = surfaces.forEach { assertContrast(c.outline, it, 3f) }

    private fun assertContrast(fg: Color, bg: Color, min: Float) {
        val (hi, lo) = listOf(fg.luminance(), bg.luminance()).sortedDescending()
        val ratio = (hi + 0.05f) / (lo + 0.05f)
        assertTrue("$fg on $bg is $ratio:1, needs $min:1", ratio >= min)
    }
}
