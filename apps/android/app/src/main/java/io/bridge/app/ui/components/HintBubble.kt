package io.bridge.app.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton

enum class HintTailPosition {
    BottomStart,
    TopStart,
}

/**
 * Hand-crafted comic speech bubble inspired by the Sky, Honey & Ink visual language:
 * crisp bubble surface, 1.5dp ink border, and seamless speech tail.
 */
@Composable
fun HintBubble(
    text: String,
    modifier: Modifier = Modifier,
    title: String? = null,
    icon: ImageVector? = null,
    tailPosition: HintTailPosition = HintTailPosition.BottomStart,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
) {
    val palette = BridgeThemeTokens.palette
    val tailHeight = 10.dp

    Box(modifier = modifier.fillMaxWidth()) {
        Canvas(modifier = Modifier.matchParentSize()) {
            val strokePx = palette.borderWidth.toPx()
            val radiusPx = 14.dp.toPx()
            val tailH = tailHeight.toPx()
            val tailW = 14.dp.toPx()
            val tailX = 24.dp.toPx()

            val rectTop = if (tailPosition == HintTailPosition.TopStart) tailH else 0f
            val rectBottom = if (tailPosition == HintTailPosition.BottomStart) size.height - tailH else size.height
            val rectHeight = (rectBottom - rectTop).coerceAtLeast(1f)

            // Offset ink drop shadow
            val shadowOff = 2.dp.toPx()
            drawRoundRect(
                color = palette.shadow.copy(alpha = if (palette.isDark) 0.4f else 0.85f),
                topLeft = Offset(shadowOff, rectTop + shadowOff),
                size = Size(size.width - shadowOff, rectHeight),
                cornerRadius = CornerRadius(radiusPx, radiusPx),
            )

            // Main bubble body
            drawRoundRect(
                color = palette.bubbleBg,
                topLeft = Offset(0f, rectTop),
                size = Size(size.width - shadowOff, rectHeight),
                cornerRadius = CornerRadius(radiusPx, radiusPx),
            )
            drawRoundRect(
                color = palette.border,
                topLeft = Offset(0f, rectTop),
                size = Size(size.width - shadowOff, rectHeight),
                cornerRadius = CornerRadius(radiusPx, radiusPx),
                style = Stroke(width = strokePx),
            )

            // Seamless comic speech tail
            val fillTail = Path()
            val outlineTail = Path()
            if (tailPosition == HintTailPosition.BottomStart) {
                val baseY = rectBottom - strokePx * 0.5f
                fillTail.moveTo(tailX, baseY - strokePx)
                fillTail.lineTo(tailX - 4.dp.toPx(), size.height)
                fillTail.lineTo(tailX + tailW, baseY - strokePx)
                fillTail.close()

                outlineTail.moveTo(tailX, rectBottom)
                outlineTail.lineTo(tailX - 4.dp.toPx(), size.height)
                outlineTail.lineTo(tailX + tailW, rectBottom)
            } else {
                val baseY = rectTop + strokePx * 0.5f
                fillTail.moveTo(tailX, baseY + strokePx)
                fillTail.lineTo(tailX - 4.dp.toPx(), 0f)
                fillTail.lineTo(tailX + tailW, baseY + strokePx)
                fillTail.close()

                outlineTail.moveTo(tailX, rectTop)
                outlineTail.lineTo(tailX - 4.dp.toPx(), 0f)
                outlineTail.lineTo(tailX + tailW, rectTop)
            }
            drawPath(fillTail, color = palette.bubbleBg)
            drawPath(
                outlineTail,
                color = palette.border,
                style = Stroke(width = strokePx, cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = 14.dp,
                    end = 16.dp,
                    top = if (tailPosition == HintTailPosition.TopStart) 10.dp + tailHeight else 10.dp,
                    bottom = if (tailPosition == HintTailPosition.BottomStart) 10.dp + tailHeight else 10.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (icon != null) {
                    Icon(
                        imageVector = icon,
                        contentDescription = null,
                        tint = palette.amber,
                        modifier = Modifier
                            .padding(top = 2.dp)
                            .size(18.dp),
                    )
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    if (!title.isNullOrBlank()) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.titleSmall,
                            color = palette.textPrimary,
                        )
                    }
                    Text(
                        text = text,
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.textPrimary,
                    )
                }
            }
            if (!actionLabel.isNullOrBlank() && onAction != null) {
                Spacer(Modifier.height(4.dp))
                HoneyButton(onClick = onAction) {
                    Text(actionLabel)
                }
            }
        }
    }
}
