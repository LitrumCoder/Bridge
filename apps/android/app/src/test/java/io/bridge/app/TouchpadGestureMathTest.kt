package io.bridge.app

import io.bridge.app.ui.TouchpadMotionAccumulator
import org.junit.Assert.assertEquals
import org.junit.Test

class TouchpadGestureMathTest {
    @Test
    fun motionAccumulatorPreservesFractionalPixelsAndScales() {
        val acc = TouchpadMotionAccumulator()
        assertEquals(0 to 0, acc.consumeMove(0.6f, -0.6f, 1.0f))
        assertEquals(1 to -1, acc.consumeMove(0.6f, -0.6f, 1.0f))
        acc.reset()
        assertEquals(3 to -2, acc.consumeMove(1.5f, -1.0f, 2.0f))
    }

    @Test
    fun wheelAccumulatorClampsAndConvertsToNotches() {
        val acc = TouchpadMotionAccumulator()
        assertEquals(0 to 120, acc.consumeWheel(0f, 24f))
        assertEquals(0 to -12000, acc.consumeWheel(0f, -10000f))
    }
}
