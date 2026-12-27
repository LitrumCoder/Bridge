package io.bridge.app.ui.theme

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class BridgeThemeMode(val key: String) {
    DaySky("day_sky"),
    DuskHive("dusk_hive"),
    System("system"),
    ;

    companion object {
        fun fromKey(key: String?): BridgeThemeMode =
            entries.firstOrNull { it.key == key } ?: DaySky
    }
}

@Immutable
data class BridgePalette(
    val isDark: Boolean,
    val skyHeader: Color,
    val canvas: Color,
    val card: Color,
    val cardWarm: Color,
    val cloudAccent: Color,
    val cloudEdge: Color,
    val ink: Color,
    val border: Color,
    val shadow: Color,
    val textPrimary: Color,
    val textMuted: Color,
    val honey: Color,
    val onHoney: Color,
    val amber: Color,
    val online: Color,
    val error: Color,
    val bubbleBg: Color,
    val borderWidth: Dp = 1.5.dp,
)

val DaySkyPalette = BridgePalette(
    isDark = false,
    skyHeader = Color(0xFF8EE0FF),
    canvas = Color(0xFFE9F8FF),
    card = Color(0xFFFFFDF5),
    cardWarm = Color(0xFFFFF5D6),
    cloudAccent = Color(0xFFFCE5B8),
    cloudEdge = Color(0xFFF2C694),
    ink = Color(0xFF16120F),
    border = Color(0xFF16120F),
    shadow = Color(0xFF16120F),
    textPrimary = Color(0xFF16120F),
    textMuted = Color(0xFF4F463D),
    honey = Color(0xFFF7C927),
    onHoney = Color(0xFF16120F),
    amber = Color(0xFFC45724),
    online = Color(0xFF1F8A4C),
    error = Color(0xFFC93B2B),
    bubbleBg = Color(0xFFFFFFFF),
)

val DuskHivePalette = BridgePalette(
    isDark = true,
    skyHeader = Color(0xFF121B28),
    canvas = Color(0xFF0E1622),
    card = Color(0xFF1A2434),
    cardWarm = Color(0xFF212E42),
    cloudAccent = Color(0xFF27374F),
    cloudEdge = Color(0xFFE8A87C),
    ink = Color(0xFF16120F),
    border = Color(0xFF33455E),
    shadow = Color(0xFF060B12),
    textPrimary = Color(0xFFFFF8E7),
    textMuted = Color(0xFFC4B9A5),
    honey = Color(0xFFF7C927),
    onHoney = Color(0xFF16120F),
    amber = Color(0xFFE8A87C),
    online = Color(0xFF3FD07D),
    error = Color(0xFFF26C5B),
    bubbleBg = Color(0xFF1A2434),
)

val LocalBridgePalette = staticCompositionLocalOf { DaySkyPalette }

object BridgeThemeTokens {
    val palette: BridgePalette
        @Composable get() = LocalBridgePalette.current
}

private val DaySkyColorScheme = lightColorScheme(
    primary = DaySkyPalette.honey,
    onPrimary = DaySkyPalette.onHoney,
    primaryContainer = DaySkyPalette.cardWarm,
    onPrimaryContainer = DaySkyPalette.ink,
    secondary = DaySkyPalette.amber,
    onSecondary = Color(0xFFFFFDF5),
    secondaryContainer = DaySkyPalette.cloudAccent,
    onSecondaryContainer = DaySkyPalette.ink,
    tertiary = DaySkyPalette.online,
    onTertiary = Color(0xFFFFFDF5),
    tertiaryContainer = DaySkyPalette.cloudEdge,
    onTertiaryContainer = DaySkyPalette.ink,
    background = DaySkyPalette.canvas,
    onBackground = DaySkyPalette.textPrimary,
    surface = DaySkyPalette.card,
    onSurface = DaySkyPalette.textPrimary,
    surfaceVariant = DaySkyPalette.cardWarm,
    onSurfaceVariant = DaySkyPalette.textMuted,
    outline = DaySkyPalette.border,
    outlineVariant = DaySkyPalette.cloudEdge,
    error = DaySkyPalette.error,
    onError = Color(0xFFFFFDF5),
    errorContainer = Color(0xFFFFE4E0),
    onErrorContainer = Color(0xFF691810),
)

private val DuskHiveColorScheme = darkColorScheme(
    primary = DuskHivePalette.honey,
    onPrimary = DuskHivePalette.onHoney,
    primaryContainer = DuskHivePalette.cardWarm,
    onPrimaryContainer = DuskHivePalette.textPrimary,
    secondary = DuskHivePalette.amber,
    onSecondary = DuskHivePalette.ink,
    secondaryContainer = DuskHivePalette.cloudAccent,
    onSecondaryContainer = DuskHivePalette.textPrimary,
    tertiary = DuskHivePalette.online,
    onTertiary = DuskHivePalette.ink,
    tertiaryContainer = Color(0xFF1D382B),
    onTertiaryContainer = Color(0xFFBDF5D3),
    background = DuskHivePalette.canvas,
    onBackground = DuskHivePalette.textPrimary,
    surface = DuskHivePalette.card,
    onSurface = DuskHivePalette.textPrimary,
    surfaceVariant = DuskHivePalette.cardWarm,
    onSurfaceVariant = DuskHivePalette.textMuted,
    outline = DuskHivePalette.border,
    outlineVariant = Color(0xFF28384F),
    error = DuskHivePalette.error,
    onError = DuskHivePalette.ink,
    errorContainer = Color(0xFF4A1D19),
    onErrorContainer = Color(0xFFFFD8D3),
)

private val BridgeTypography = Typography(
    headlineMedium = TextStyle(
        fontWeight = FontWeight.ExtraBold,
        fontSize = 26.sp,
        lineHeight = 32.sp,
        letterSpacing = (-0.25).sp,
    ),
    titleLarge = TextStyle(
        fontWeight = FontWeight.ExtraBold,
        fontSize = 20.sp,
        lineHeight = 26.sp,
    ),
    titleMedium = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 16.sp,
        lineHeight = 22.sp,
    ),
    titleSmall = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 14.sp,
        lineHeight = 19.sp,
        letterSpacing = 0.1.sp,
    ),
    bodyMedium = TextStyle(
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 20.sp,
    ),
    bodySmall = TextStyle(
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 17.sp,
    ),
    labelLarge = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 13.sp,
        lineHeight = 18.sp,
    ),
    labelSmall = TextStyle(
        fontWeight = FontWeight.SemiBold,
        fontSize = 11.sp,
        lineHeight = 14.sp,
    ),
)

@Composable
fun BridgeTheme(
    themeMode: BridgeThemeMode = BridgeThemeMode.DaySky,
    content: @Composable () -> Unit,
) {
    val useDark = when (themeMode) {
        BridgeThemeMode.DaySky -> false
        BridgeThemeMode.DuskHive -> true
        BridgeThemeMode.System -> isSystemInDarkTheme()
    }
    val palette = if (useDark) DuskHivePalette else DaySkyPalette
    val colorScheme = if (useDark) DuskHiveColorScheme else DaySkyColorScheme

    CompositionLocalProvider(LocalBridgePalette provides palette) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = BridgeTypography,
            content = content,
        )
    }
}

/**
 * Warm tactile card with a crisp 1.5dp ink border and subtle offset drop shadow.
 */
@Composable
fun SkyInkCard(
    modifier: Modifier = Modifier,
    warm: Boolean = false,
    containerColor: Color? = null,
    contentPadding: Dp = 14.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    val shape = RoundedCornerShape(16.dp)
    val bg = containerColor ?: if (warm) palette.cardWarm else palette.card

    Box(modifier = modifier) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .offset(x = 2.dp, y = 2.dp)
                .background(palette.shadow.copy(alpha = if (palette.isDark) 0.45f else 0.9f), shape),
        )
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = shape,
            color = bg,
            contentColor = palette.textPrimary,
            border = BorderStroke(palette.borderWidth, palette.border),
        ) {
            Column(
                modifier = Modifier.padding(contentPadding),
                content = content,
            )
        }
    }
}

/**
 * Primary Honey action button (#F7C927 fill, strict #16120F ink label & 1.5dp border).
 */
@Composable
fun HoneyButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    Button(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier,
        shape = RoundedCornerShape(12.dp),
        border = BorderStroke(
            palette.borderWidth,
            if (enabled) palette.border else palette.border.copy(alpha = 0.4f),
        ),
        colors = ButtonDefaults.buttonColors(
            containerColor = palette.honey,
            contentColor = palette.onHoney,
            disabledContainerColor = palette.honey.copy(alpha = 0.4f),
            disabledContentColor = palette.onHoney.copy(alpha = 0.55f),
        ),
        contentPadding = contentPadding,
        content = content,
    )
}

/**
 * Secondary Ink-outlined button styled in the Sky, Honey & Ink language.
 */
@Composable
fun InkOutlinedButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    OutlinedButton(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier,
        shape = RoundedCornerShape(12.dp),
        border = BorderStroke(
            palette.borderWidth,
            if (enabled) palette.border else palette.border.copy(alpha = 0.4f),
        ),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = palette.card,
            contentColor = palette.textPrimary,
        ),
        contentPadding = contentPadding,
        content = content,
    )
}

@Composable
fun StatusPill(
    label: String,
    dotColor: Color,
    modifier: Modifier = Modifier,
    backgroundColor: Color? = null,
    textColor: Color? = null,
) {
    val palette = BridgeThemeTokens.palette
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(999.dp),
        color = backgroundColor ?: palette.cloudAccent,
        border = BorderStroke(1.2.dp, palette.border),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(8.dp)
                    .background(dotColor, CircleShape)
                    .border(1.dp, palette.border, CircleShape),
            )
            Spacer(Modifier.width(6.dp))
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                color = textColor ?: palette.textPrimary,
            )
        }
    }
}

/**
 * 100% original Canvas-drawn Bridge bumblebee emblem for the top bar and hero headers.
 */
@Composable
fun BridgeBeeMark(
    modifier: Modifier = Modifier.size(28.dp),
) {
    val palette = BridgeThemeTokens.palette
    val ink = Color(0xFF16120F)
    val honey = palette.honey
    val wingAmber = Color(0xFFC45724)
    val wingLight = Color(0xFFF2C694)
    val eyeCream = Color(0xFFFFFDF5)

    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val stroke = (w * 0.065f).coerceAtLeast(1.4f)

        // Rear amber wing
        drawOval(
            color = wingAmber,
            topLeft = Offset(w * 0.40f, h * 0.12f),
            size = Size(w * 0.30f, h * 0.34f),
        )
        drawOval(
            color = ink,
            topLeft = Offset(w * 0.40f, h * 0.12f),
            size = Size(w * 0.30f, h * 0.34f),
            style = Stroke(width = stroke),
        )
        // Front warm wing
        drawOval(
            color = wingLight,
            topLeft = Offset(w * 0.28f, h * 0.16f),
            size = Size(w * 0.28f, h * 0.32f),
        )
        drawOval(
            color = ink,
            topLeft = Offset(w * 0.28f, h * 0.16f),
            size = Size(w * 0.28f, h * 0.32f),
            style = Stroke(width = stroke),
        )

        // Honey body
        val bodyLeft = w * 0.26f
        val bodyTop = h * 0.38f
        val bodyW = w * 0.60f
        val bodyH = h * 0.44f
        drawOval(color = honey, topLeft = Offset(bodyLeft, bodyTop), size = Size(bodyW, bodyH))
        // Ink stripes
        drawLine(
            color = ink,
            start = Offset(w * 0.50f, h * 0.40f),
            end = Offset(w * 0.50f, h * 0.80f),
            strokeWidth = w * 0.10f,
        )
        drawLine(
            color = ink,
            start = Offset(w * 0.68f, h * 0.43f),
            end = Offset(w * 0.68f, h * 0.77f),
            strokeWidth = w * 0.09f,
        )
        drawOval(
            color = ink,
            topLeft = Offset(bodyLeft, bodyTop),
            size = Size(bodyW, bodyH),
            style = Stroke(width = stroke),
        )

        // Head
        drawCircle(
            color = ink,
            radius = w * 0.18f,
            center = Offset(w * 0.28f, h * 0.58f),
        )
        // Eye spark
        drawCircle(
            color = eyeCream,
            radius = w * 0.055f,
            center = Offset(w * 0.23f, h * 0.54f),
        )
        // Antennae
        val antPath = Path().apply {
            moveTo(w * 0.22f, h * 0.43f)
            quadraticTo(w * 0.14f, h * 0.28f, w * 0.08f, h * 0.31f)
        }
        drawPath(antPath, color = ink, style = Stroke(width = stroke * 0.85f, cap = StrokeCap.Round))
    }
}
