package io.bridge.app.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.TouchApp
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToDown
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.bridge.app.R
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.UiAppState
import io.bridge.app.ui.HidKeys
import io.bridge.app.ui.TouchpadMotionAccumulator
import io.bridge.app.ui.components.HintBubble
import io.bridge.app.ui.components.HintTailPosition
import io.bridge.app.ui.theme.BridgeThemeTokens
import io.bridge.app.ui.theme.HoneyButton
import io.bridge.app.ui.theme.InkOutlinedButton
import io.bridge.app.ui.theme.SkyInkCard

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TouchpadScreen(
    state: UiAppState,
    onSelectTarget: (String) -> Unit,
    onMove: (Int, Int) -> Unit,
    onClick: (MouseButtonKind) -> Unit,
    onButton: (MouseButtonKind, Boolean) -> Unit,
    onWheel: (Int, Int) -> Unit,
    onKey: (Int, Boolean) -> Unit,
    onSendText: (String) -> Unit,
    onReleaseAll: () -> Unit,
) {
    val palette = BridgeThemeTokens.palette
    var sensitivity by remember { mutableFloatStateOf(1.25f) }
    var textDraft by remember { mutableStateOf("") }
    var leftDragHeld by remember { mutableStateOf(false) }
    var ctrlHeld by remember { mutableStateOf(false) }
    var shiftHeld by remember { mutableStateOf(false) }
    var altHeld by remember { mutableStateOf(false) }
    var guiHeld by remember { mutableStateOf(false) }
    val acc = remember { TouchpadMotionAccumulator() }

    val targetId = state.activeTouchpadTargetId

    DisposableEffect(targetId) {
        onDispose {
            onReleaseAll()
            acc.reset()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = stringResource(R.string.touchpad_target_title),
            style = MaterialTheme.typography.titleMedium,
            color = palette.textPrimary,
        )
        if (state.peers.isEmpty()) {
            HintBubble(
                text = stringResource(R.string.touchpad_empty_hint),
                icon = Icons.Filled.TouchApp,
                tailPosition = HintTailPosition.BottomStart,
            )
        } else {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                state.peers.forEach { peer ->
                    FilterChip(
                        selected = peer.id == targetId,
                        onClick = { onSelectTarget(peer.id) },
                        label = {
                            val offSuffix = if (peer.connected) {
                                ""
                            } else {
                                " (${stringResource(R.string.devices_offline)})"
                            }
                            Text("${peer.name ?: peer.fingerprint}$offSuffix")
                        },
                        colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = palette.honey,
                            selectedLabelColor = palette.onHoney,
                            containerColor = palette.card,
                            labelColor = palette.textPrimary,
                        ),
                        border = FilterChipDefaults.filterChipBorder(
                            enabled = true,
                            selected = peer.id == targetId,
                            borderColor = palette.border,
                            selectedBorderColor = palette.border,
                            borderWidth = 1.2.dp,
                            selectedBorderWidth = 1.5.dp,
                        ),
                    )
                }
            }
        }

        // Tactile warm cream touchpad surface with 1.5dp ink border
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(235.dp)
                .background(palette.cardWarm, RoundedCornerShape(18.dp))
                .border(
                    width = palette.borderWidth,
                    color = palette.border,
                    shape = RoundedCornerShape(18.dp),
                )
                .testTag("touchpad_surface")
                .pointerInput(targetId, sensitivity) {
                    if (targetId == null) return@pointerInput
                    awaitPointerEventScope {
                        var maxFingers = 0
                        var movedTotal = 0f
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Main)
                            val active = event.changes.filter { it.pressed }
                            maxFingers = maxOf(maxFingers, event.changes.count { it.pressed || it.changedToUp() })
                            if (event.changes.any { it.changedToDown() } && active.size == 1) {
                                movedTotal = 0f
                                acc.reset()
                            }
                            when (active.size) {
                                1 -> {
                                    val c = active.first()
                                    val delta = c.positionChange()
                                    movedTotal += kotlin.math.abs(delta.x) + kotlin.math.abs(delta.y)
                                    val (dx, dy) = acc.consumeMove(delta.x, delta.y, sensitivity)
                                    if (dx != 0 || dy != 0) onMove(dx, dy)
                                    c.consume()
                                }

                                2 -> {
                                    val avgDx = active.map { it.positionChange().x }.average().toFloat()
                                    val avgDy = active.map { it.positionChange().y }.average().toFloat()
                                    movedTotal += kotlin.math.abs(avgDx) + kotlin.math.abs(avgDy)
                                    val (wx, wy) = acc.consumeWheel(-avgDx, avgDy)
                                    if (wx != 0 || wy != 0) onWheel(wx, wy)
                                    active.forEach { it.consume() }
                                }
                            }
                            if (active.isEmpty() && event.changes.all { !it.pressed }) {
                                if (movedTotal < 18f) {
                                    when (maxFingers) {
                                        1 -> onClick(MouseButtonKind.Left)
                                        2 -> onClick(MouseButtonKind.Right)
                                    }
                                }
                                maxFingers = 0
                                movedTotal = 0f
                                acc.reset()
                            }
                        }
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.padding(16.dp),
            ) {
                Icon(
                    imageVector = Icons.Filled.TouchApp,
                    contentDescription = null,
                    tint = palette.amber,
                    modifier = Modifier.size(28.dp),
                )
                Text(
                    text = if (targetId == null) {
                        stringResource(R.string.touchpad_no_target)
                    } else {
                        stringResource(R.string.touchpad_gesture_hint)
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.textMuted,
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            InkOutlinedButton(
                onClick = { onClick(MouseButtonKind.Left) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
            ) {
                Text(stringResource(R.string.touchpad_left))
            }
            InkOutlinedButton(
                onClick = { onClick(MouseButtonKind.Middle) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
            ) {
                Text(stringResource(R.string.touchpad_middle))
            }
            InkOutlinedButton(
                onClick = { onClick(MouseButtonKind.Right) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 8.dp),
            ) {
                Text(stringResource(R.string.touchpad_right))
            }
            FilterChip(
                selected = leftDragHeld,
                onClick = {
                    val next = !leftDragHeld
                    leftDragHeld = next
                    onButton(MouseButtonKind.Left, next)
                },
                label = { Text(stringResource(R.string.touchpad_drag)) },
                enabled = targetId != null,
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = palette.honey,
                    selectedLabelColor = palette.onHoney,
                    containerColor = palette.card,
                    labelColor = palette.textPrimary,
                ),
            )
        }

        SkyInkCard(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(R.string.touchpad_sensitivity, sensitivity),
                style = MaterialTheme.typography.bodySmall,
            )
            Slider(
                value = sensitivity,
                onValueChange = { sensitivity = it },
                valueRange = 0.5f..2.5f,
                colors = SliderDefaults.colors(
                    thumbColor = palette.honey,
                    activeTrackColor = palette.amber,
                    inactiveTrackColor = palette.cloudAccent,
                ),
            )

            Spacer(Modifier.height(6.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = textDraft,
                    onValueChange = { textDraft = it },
                    label = { Text(stringResource(R.string.touchpad_type_label)) },
                    singleLine = true,
                    modifier = Modifier
                        .weight(1f)
                        .testTag("touchpad_text_input"),
                )
                HoneyButton(
                    onClick = {
                        if (textDraft.isNotEmpty()) {
                            onSendText(textDraft)
                            textDraft = ""
                        }
                    },
                    enabled = targetId != null && textDraft.isNotEmpty(),
                    modifier = Modifier.testTag("touchpad_send_text_btn"),
                ) {
                    Text(stringResource(R.string.action_send))
                }
            }

            Spacer(Modifier.height(10.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val chipColors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = palette.honey,
                    selectedLabelColor = palette.onHoney,
                    containerColor = palette.card,
                    labelColor = palette.textPrimary,
                )
                FilterChip(
                    selected = ctrlHeld,
                    onClick = {
                        ctrlHeld = !ctrlHeld
                        onKey(HidKeys.LEFT_CTRL, ctrlHeld)
                    },
                    label = { Text("Ctrl") },
                    enabled = targetId != null,
                    colors = chipColors,
                )
                FilterChip(
                    selected = shiftHeld,
                    onClick = {
                        shiftHeld = !shiftHeld
                        onKey(HidKeys.LEFT_SHIFT, shiftHeld)
                    },
                    label = { Text("Shift") },
                    enabled = targetId != null,
                    colors = chipColors,
                )
                FilterChip(
                    selected = altHeld,
                    onClick = {
                        altHeld = !altHeld
                        onKey(HidKeys.LEFT_ALT, altHeld)
                    },
                    label = { Text("Alt") },
                    enabled = targetId != null,
                    colors = chipColors,
                )
                FilterChip(
                    selected = guiHeld,
                    onClick = {
                        guiHeld = !guiHeld
                        onKey(HidKeys.LEFT_GUI, guiHeld)
                    },
                    label = { Text("Win/Cmd") },
                    enabled = targetId != null,
                    colors = chipColors,
                )
                listOf(
                    "Esc" to HidKeys.ESCAPE,
                    "Tab" to HidKeys.TAB,
                    "Enter" to HidKeys.ENTER,
                    "Bksp" to HidKeys.BACKSPACE,
                    "Up" to HidKeys.UP,
                    "Down" to HidKeys.DOWN,
                    "Left" to HidKeys.LEFT,
                    "Right" to HidKeys.RIGHT,
                ).forEach { (label, code) ->
                    InkOutlinedButton(
                        onClick = {
                            onKey(code, true)
                            onKey(code, false)
                        },
                        enabled = targetId != null,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Text(label)
                    }
                }
            }
        }
    }
}
