package io.bridge.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.bridge.ffi.BridgeEventListener
import io.bridge.ffi.BridgeNode
import io.bridge.ffi.FfiConfig
import io.bridge.ffi.FfiNodeEvent
import io.bridge.ffi.bridgeVersion
import io.bridge.ffi.parseQrUri
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

@RunWith(AndroidJUnit4::class)
class FfiBridgeInstrumentedTest {
    @Test
    fun rustFfiNodesPairAndExchangeClipboardAndFilesOverLoopback() {
        assertTrue(bridgeVersion().isNotEmpty())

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
                        it.transfer.savedPaths.is_empty().not()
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
