package io.bridge.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.bridge.ffi.AndroidControlEvent
import io.bridge.ffi.BridgeEventListener
import io.bridge.ffi.BridgeNode
import io.bridge.ffi.ControlCommand
import io.bridge.ffi.FfiConfig
import io.bridge.ffi.FfiNodeEvent
import io.bridge.ffi.bridgeVersion
import io.bridge.ffi.isValidOpenUrl
import io.bridge.ffi.parseQrUri
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

@RunWith(AndroidJUnit4::class)
class FfiBridgeInstrumentedTest {
    @Test
    fun rustFfiNodesPairAndExchangeClipboardFilesControlAndDoctorOverLoopback() {
        assertTrue(bridgeVersion().isNotEmpty())
        assertTrue(isValidOpenUrl("https://github.com/LitrumCoder/Bridge"))
        assertFalse(isValidOpenUrl("javascript:alert(1)"))

        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(ctx.cacheDir, "ffi-test-${System.currentTimeMillis()}").apply {
            deleteRecursively()
            mkdirs()
        }

        val eventsA = CopyOnWriteArrayList<FfiNodeEvent>()
        val eventsB = CopyOnWriteArrayList<FfiNodeEvent>()

        val nodeA = BridgeNode.start(
            FfiConfig(
                name = "Phone-A",
                dataDir = File(root, "a-data").absolutePath,
                incomingDir = File(root, "a-in").absolutePath,
                port = 0u,
                hideName = false,
                confirmIncomingFiles = false,
                enableMdns = false,
            ),
            object : BridgeEventListener {
                override fun onEvent(event: FfiNodeEvent) {
                    eventsA.add(event)
                }
            },
        )
        val nodeB = BridgeNode.start(
            FfiConfig(
                name = "Node-B",
                dataDir = File(root, "b-data").absolutePath,
                incomingDir = File(root, "b-in").absolutePath,
                port = 0u,
                hideName = false,
                confirmIncomingFiles = false,
                enableMdns = false,
            ),
            object : BridgeEventListener {
                override fun onEvent(event: FfiNodeEvent) {
                    eventsB.add(event)
                }
            },
        )

        try {
            val lic = nodeA.licenseStatus()
            assertEquals("trial", lic.tier)
            assertTrue(lic.fleetControlEnabled)

            val diag = nodeA.diagnoseNetwork()
            assertEquals("android", diag.os)
            assertTrue(diag.quicPort > 0u)

            val invite = nodeB.openPairing()
            val preview = parseQrUri(invite.qrUri)
            assertNotNull(preview)

            val portB = nodeB.status().listenAddr.substringAfterLast(':')
            val pairedId = nodeA.pairCode("127.0.0.1:$portB", invite.code)
            assertEquals(nodeB.status().deviceId, pairedId)

            waitUntil(5_000) {
                nodeA.devices().any { it.id == pairedId && it.connected } &&
                    nodeB.devices().any { it.connected }
            }

            // Local telemetry -> peer receives PeerTelemetry.
            nodeB.updateLocalTelemetry(
                batteryPercent = 88.toUByte(),
                batteryCharging = true,
                volume = 66.toUByte(),
                muted = false,
                screenLocked = false,
                activeNetwork = "Wi-Fi",
            )
            waitUntil(5_000) {
                nodeA.devices().any {
                    it.id == pairedId && it.telemetry?.batteryPercent == 88.toUByte()
                }
            }

            // Fleet Control command A -> B delivers AndroidControlEvent to B's listener.
            val ctrlRes = nodeA.sendControl(pairedId, ControlCommand.SetVolume(42.toUByte()))
            assertTrue(ctrlRes.ok)
            waitUntil(5_000) {
                eventsB.any { ev ->
                    val cmd = (ev as? FfiNodeEvent.ControlCommand)?.command
                    cmd is AndroidControlEvent.SetVolume && cmd.percent == 42.toUByte()
                }
            }

            nodeA.pushClipboardText("hello-from-android-ffi")
            waitUntil(5_000) {
                eventsB.any { it is FfiNodeEvent.ClipboardText && it.text == "hello-from-android-ffi" }
            }

            val payload = "Bridge FFI file transfer OK".encodeToByteArray()
            val srcFile = File(root, "sample.txt").apply { writeBytes(payload) }
            val tid = nodeA.sendFiles(pairedId, listOf(srcFile.absolutePath))
            waitUntil(
                30_000,
                diag = {
                    "tid=$tid, aTransfers=${nodeA.transfers()}, bTransfers=${nodeB.transfers()}, " +
                        "bIn=${File(root, "b-in").listFiles()?.map { it.name }}, " +
                        "eventsA=$eventsA, eventsB=$eventsB"
                },
            ) {
                eventsB.any {
                    it is FfiNodeEvent.TransferUpdated &&
                        it.transfer.id == tid &&
                        it.transfer.state == "done" &&
                        it.transfer.savedPaths.isNotEmpty()
                }
            }
            val savedPath = eventsB
                .filterIsInstance<FfiNodeEvent.TransferUpdated>()
                .first { it.transfer.id == tid && it.transfer.state == "done" }
                .transfer.savedPaths.first()
            assertArrayEquals(payload, File(savedPath).readBytes())
        } finally {
            nodeA.shutdown()
            nodeB.shutdown()
            nodeA.close()
            nodeB.close()
            root.deleteRecursively()
        }
    }

    private fun waitUntil(timeoutMs: Long, diag: () -> String = { "" }, pred: () -> Boolean) {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            if (pred()) return
            Thread.sleep(25)
        }
        val extra = diag().takeIf { it.isNotEmpty() }?.let { " | $it" }.orEmpty()
        assertTrue("Condition timed out after ${timeoutMs}ms$extra", pred())
    }
}
