package io.bridge.app.ui

import kotlin.math.truncate

class TouchpadMotionAccumulator {
    private var remMoveX = 0f
    private var remMoveY = 0f
    private var remWheelX = 0f
    private var remWheelY = 0f

    fun consumeMove(dxPx: Float, dyPx: Float, sensitivity: Float): Pair<Int, Int> {
        val factor = sensitivity.coerceIn(0.4f, 3.0f)
        remMoveX += dxPx * factor
        remMoveY += dyPx * factor
        val ix = truncate(remMoveX).toInt()
        val iy = truncate(remMoveY).toInt()
        remMoveX -= ix
        remMoveY -= iy
        return ix to iy
    }

    fun consumeWheel(dxPx: Float, dyPx: Float): Pair<Int, Int> {
        // Map ~24 px finger motion to one 120-unit wheel notch.
        remWheelX += dxPx * 5f
        remWheelY += dyPx * 5f
        val ix = truncate(remWheelX).toInt().coerceIn(-12000, 12000)
        val iy = truncate(remWheelY).toInt().coerceIn(-12000, 12000)
        remWheelX -= ix
        remWheelY -= iy
        return ix to iy
    }

    fun reset() {
        remMoveX = 0f
        remMoveY = 0f
        remWheelX = 0f
        remWheelY = 0f
    }
}

object HidKeys {
    const val ENTER = 0x28
    const val ESCAPE = 0x29
    const val BACKSPACE = 0x2A
    const val TAB = 0x2B
    const val SPACE = 0x2C
    const val RIGHT = 0x4F
    const val LEFT = 0x50
    const val DOWN = 0x51
    const val UP = 0x52
    const val LEFT_CTRL = 0xE0
    const val LEFT_SHIFT = 0xE1
    const val LEFT_ALT = 0xE2
    const val LEFT_GUI = 0xE3
}
