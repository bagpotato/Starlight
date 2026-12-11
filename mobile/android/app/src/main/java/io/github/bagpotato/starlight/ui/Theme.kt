package io.github.bagpotato.starlight.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.bagpotato.starlight.R
import io.github.bagpotato.starlight.data.ThemeMode

/** Tokens from the mobile plan (`--sl-*`, `light-dark(...)`). */
@Immutable
data class SlColors(
    val dark: Boolean,
    val canvas: Color,
    val canvasSubtle: Color,
    val card: Color,
    val cardHover: Color,
    val cell: Color,
    val ink: Color,
    val inkSoft: Color,
    val accent: Color,
    val accentSoft: Color,
    val accentInk: Color,
    val border: Color,
    val borderStrong: Color,
    val danger: Color,
    val dangerSoft: Color,
    val warning: Color,
    val success: Color,
    val successSoft: Color,
    val private: Color,
    val privateSoft: Color,
    val glass: Color,
    val glassStrong: Color,
    val rim: Color,
    val backdrop: Color,
    val scrim: Color,
)

val LightSl = SlColors(
    dark = false,
    canvas = Color(0xFFEEF3FA), canvasSubtle = Color(0xFFE5EDF8), card = Color(0xFFF9FBFF), cardHover = Color(0xFFFFFFFF),
    cell = Color(0xFFDCE7F8), ink = Color(0xFF141D2E), inkSoft = Color(0xFF53607A),
    accent = Color(0xFF2F66F5), accentSoft = Color(0xFFE6EFFF), accentInk = Color(0xFF1F4FD1),
    border = Color(0x1A223454), borderStrong = Color(0x2E223454),
    danger = Color(0xFFD93848), dangerSoft = Color(0xFFFDEBED), warning = Color(0xFFC87A10),
    success = Color(0xFF18864B), successSoft = Color(0xFFE6F7EE),
    private = Color(0xFF6D3DF2), privateSoft = Color(0xFFEFEAFF),
    glass = Color(0xCCF6FAFF), glassStrong = Color(0xEBFAFCFF), rim = Color(0xD9FFFFFF),
    backdrop = Color(0x570E1626), scrim = Color(0xE60A1020),
)

val DarkSl = SlColors(
    dark = true,
    canvas = Color(0xFF0D1424), canvasSubtle = Color(0xFF121B2F), card = Color(0xFF152036), cardHover = Color(0xFF1B2842),
    cell = Color(0xFF1F2B46), ink = Color(0xFFEEF3FC), inkSoft = Color(0xFFA3B1CC),
    accent = Color(0xFF5B8CFF), accentSoft = Color(0x2E5B8CFF), accentInk = Color(0xFF9BB8FF),
    border = Color(0x24A8C2E8), borderStrong = Color(0x3DA8C2E8),
    danger = Color(0xFFF25F6E), dangerSoft = Color(0x2EF25F6E), warning = Color(0xFFF0A83A),
    success = Color(0xFF43C67E), successSoft = Color(0x2E43C67E),
    private = Color(0xFFA285FF), privateSoft = Color(0x2EA285FF),
    glass = Color(0xC7121C30), glassStrong = Color(0xEB141F36), rim = Color(0x24FFFFFF),
    backdrop = Color(0x94040812), scrim = Color(0xE60A1020),
)

private val LocalSl = staticCompositionLocalOf { DarkSl }

/** Current palette. */
val Sl: SlColors
    @Composable @ReadOnlyComposable get() = LocalSl.current

@OptIn(ExperimentalTextApi::class)
private fun onest(weight: FontWeight) =
    Font(R.font.onest, weight = weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))

val Onest = FontFamily(
    onest(FontWeight.Normal), onest(FontWeight.Medium), onest(FontWeight.SemiBold), onest(FontWeight.Bold),
)

private fun typography(): Typography {
    val base = Typography()
    fun TextStyle.o() = copy(fontFamily = Onest)
    return Typography(
        displayLarge = base.displayLarge.o(), displayMedium = base.displayMedium.o(), displaySmall = base.displaySmall.o(),
        headlineLarge = base.headlineLarge.o(), headlineMedium = base.headlineMedium.o(), headlineSmall = base.headlineSmall.o(),
        titleLarge = base.titleLarge.o(), titleMedium = base.titleMedium.o(), titleSmall = base.titleSmall.o(),
        bodyLarge = base.bodyLarge.o(), bodyMedium = base.bodyMedium.o(), bodySmall = base.bodySmall.o(),
        labelLarge = base.labelLarge.o(), labelMedium = base.labelMedium.o(), labelSmall = base.labelSmall.o(),
    )
}

@Composable
fun isDark(mode: ThemeMode): Boolean = when (mode) {
    ThemeMode.SYSTEM -> isSystemInDarkTheme()
    ThemeMode.LIGHT -> false
    ThemeMode.DARK -> true
}

@Composable
fun StarlightTheme(dark: Boolean, accent: Color? = null, content: @Composable () -> Unit) {
    val base = if (dark) DarkSl else LightSl
    // Per-space accent: lighten on dark so it keeps contrast with the slate canvas.
    val c = if (accent == null) base else base.copy(
        accent = if (dark) lerpColor(accent, Color.White, 0.22f) else accent,
        accentInk = if (dark) lerpColor(accent, Color.White, 0.45f) else lerpColor(accent, Color.Black, 0.18f),
        accentSoft = accent.copy(alpha = if (dark) 0.18f else 0.12f),
    )
    val scheme = if (dark) darkColorScheme(
        primary = c.accent, onPrimary = Color.White, primaryContainer = c.accentSoft, onPrimaryContainer = c.accentInk,
        secondary = c.accentInk, background = c.canvas, onBackground = c.ink, surface = c.canvasSubtle, onSurface = c.ink,
        surfaceVariant = c.card, onSurfaceVariant = c.inkSoft, surfaceContainer = c.card, surfaceContainerHigh = c.cardHover,
        surfaceContainerHighest = c.cell, surfaceContainerLow = c.canvasSubtle, surfaceContainerLowest = c.canvas,
        outline = c.borderStrong, outlineVariant = c.border, error = c.danger,
    ) else lightColorScheme(
        primary = c.accent, onPrimary = Color.White, primaryContainer = c.accentSoft, onPrimaryContainer = c.accentInk,
        secondary = c.accentInk, background = c.canvas, onBackground = c.ink, surface = c.card, onSurface = c.ink,
        surfaceVariant = c.canvasSubtle, onSurfaceVariant = c.inkSoft, surfaceContainer = c.card, surfaceContainerHigh = c.cardHover,
        surfaceContainerHighest = c.cell, surfaceContainerLow = c.canvasSubtle, surfaceContainerLowest = Color.White,
        outline = c.borderStrong, outlineVariant = c.border, error = c.danger,
    )
    CompositionLocalProvider(LocalSl provides c) {
        MaterialTheme(colorScheme = scheme, typography = typography(), content = content)
    }
}

fun lerpColor(a: Color, b: Color, t: Float) = Color(
    red = a.red + (b.red - a.red) * t, green = a.green + (b.green - a.green) * t,
    blue = a.blue + (b.blue - a.blue) * t, alpha = a.alpha + (b.alpha - a.alpha) * t,
)

/** Liquid-glass surface: translucent fill, a bright rim fading downwards, soft chrome shadow. */
@Composable
fun Modifier.glass(
    shape: Shape = RoundedCornerShape(24.dp),
    fill: Color = Sl.glass,
    rim: Dp = 1.dp,
    elevation: Dp = 0.dp,
): Modifier {
    val c = Sl
    return this
        .then(if (elevation > 0.dp) Modifier.shadow(elevation, shape, ambientColor = Color.Black.copy(alpha = 0.25f), spotColor = Color.Black.copy(alpha = 0.3f)) else Modifier)
        .clip(shape)
        .background(fill, shape)
        .border(BorderStroke(rim, Brush.verticalGradient(listOf(c.rim, c.border, c.border))), shape)
}

fun Long.toColor() = Color(this.toInt())
