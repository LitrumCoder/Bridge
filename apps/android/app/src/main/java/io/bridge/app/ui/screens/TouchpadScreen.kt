package io.bridge.app.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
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
import androidx.compose.ui.unit.dp
import io.bridge.app.model.MouseButtonKind
import io.bridge.app.model.UiAppState
import io.bridge.app.ui.HidKeys
import io.bridge.app.ui.TouchpadMotionAccumulator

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
        Text("Target computer", style = MaterialTheme.typography.titleSmall)
        if (state.peers.isEmpty()) {
            Text(
                text = "Pair and connect a computer to use remote touchpad and keyboard.",
                style = MaterialTheme.typography.bodySmall,
            )
        } else {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                state.peers.forEach { peer ->
                    FilterChip(
                        selected = peer.id == targetId,
                        onClick = { onSelectTarget(peer.id) },
                        label = {
                            Text("${peer.name ?: peer.fingerprint}${if (peer.connected) "" else " (offline)"}")
                        },
                    )
                }
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(230.dp)
                .background(
                    MaterialTheme.colorScheme.surfaceVariant,
                    RoundedCornerShape(16.dp),
                )
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(16.dp),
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
            Text(
                text = if (targetId == null) {
                    "No target device selected"
                } else {
                    "Touchpad: 1 finger move/tap, 2 fingers scroll/right-click"
                },
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(16.dp),
            )
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = { onClick(MouseButtonKind.Left) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
            ) {
                Text("Left")
            }
            OutlinedButton(
                onClick = { onClick(MouseButtonKind.Middle) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
            ) {
                Text("Middle")
            }
            OutlinedButton(
                onClick = { onClick(MouseButtonKind.Right) },
                enabled = targetId != null,
                modifier = Modifier.weight(1f),
            ) {
                Text("Right")
            }
            FilterChip(
                selected = leftDragHeld,
                onClick = {
                    val next = !leftDragHeld
                    leftDragHeld = next
                    onButton(MouseButtonKind.Left, next)
                },
                label = { Text("Drag") },
                enabled = targetId != null,
            )
        }

        Text("Sensitivity: ${"%.2f".format(sensitivity)}x", style = MaterialTheme.typography.bodySmall)
        Slider(
            value = sensitivity,
            onValueChange = { sensitivity = it },
            valueRange = 0.5f..2.5f,
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = textDraft,
                onValueChange = { textDraft = it },
                label = { Text("Type text to computer") },
                singleLine = true,
                modifier = Modifier
                    .weight(1f)
                    .testTag("touchpad_text_input"),
            )
            Button(
                onClick = {
                    if (textDraft.isNotEmpty()) {
                        onSendText(textDraft)
                        textDraft = ""
                    }
                },
                enabled = targetId != null && textDraft.isNotEmpty(),
                modifier = Modifier.testTag("touchpad_send_text_btn"),
            ) {
                Text("Send")
            }
        }

        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            FilterChip(
                selected = ctrlHeld,
                onClick = {
                    ctrlHeld = !ctrlHeld
                    onKey(HidKeys.LEFT_CTRL, ctrlHeld)
                },
                label = { Text("Ctrl") },
                enabled = targetId != null,
            )
            FilterChip(
                selected = shiftHeld,
                onClick = {
                    shiftHeld = !shiftHeld
                    onKey(HidKeys.LEFT_SHIFT, shiftHeld)
                },
                label = { Text("Shift") },
                enabled = targetId != null,
            )
            FilterChip(
                selected = altHeld,
                onClick = {
                    altHeld = !altHeld
                    onKey(HidKeys.LEFT_ALT, altHeld)
                },
                label = { Text("Alt") },
                enabled = targetId != null,
            )
            FilterChip(
                selected = guiHeld,
                onClick = {
                    guiHeld = !guiHeld
                    onKey(HidKeys.LEFT_GUI, guiHeld)
                },
                label = { Text("Win/Cmd") },
                enabled = targetId != null,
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
                OutlinedButton(
                    onClick = {
                        onKey(code, true)
                        onKey(code, false)
                    },
                    enabled = targetId != null,
                ) {
                    Text(label)
                }
            }
        }
    }
}
