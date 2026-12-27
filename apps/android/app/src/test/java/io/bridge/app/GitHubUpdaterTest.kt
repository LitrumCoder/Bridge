package io.bridge.app

import io.bridge.app.model.UiUpdateStatus
import io.bridge.app.update.GitHubUpdater
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketException
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

class GitHubUpdaterTest {

    private class MockHttpServer(
        private val handler: (path: String, headers: Map<String, String>) -> MockHttpResponse,
    ) : AutoCloseable {
        val requests = CopyOnWriteArrayList<Pair<String, Map<String, String>>>()
        private val socket = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
        private val running = AtomicBoolean(true)
        val port: Int = socket.localPort
        val baseUrl: String = "http://127.0.0.1:$port"

        private val worker = thread(isDaemon = true, name = "mock-updater-http") {
            while (running.get()) {
                val client = try {
                    socket.accept()
                } catch (_: SocketException) {
                    break
                } catch (_: Throwable) {
                    break
                }
                try {
                    client.use { conn ->
                        conn.soTimeout = 5_000
                        val reader = BufferedReader(InputStreamReader(conn.getInputStream(), Charsets.ISO_8859_1))
                        val requestLine = reader.readLine() ?: return@use
                        val parts = requestLine.split(" ")
                        val path = parts.getOrNull(1) ?: "/"
                        val headers = mutableMapOf<String, String>()
                        while (true) {
                            val line = reader.readLine() ?: break
                            if (line.isEmpty()) break
                            val idx = line.indexOf(':')
                            if (idx > 0) {
                                headers[line.substring(0, idx).trim().lowercase()] =
                                    line.substring(idx + 1).trim()
                            }
                        }
                        requests.add(path to headers)
                        val resp = handler(path, headers)
                        val out = conn.getOutputStream()
                        val sb = StringBuilder()
                        sb.append("HTTP/1.1 ${resp.status} ${resp.reason}\r\n")
                        sb.append("Content-Length: ${resp.body.size}\r\n")
                        sb.append("Connection: close\r\n")
                        resp.headers.forEach { (k, v) ->
                            sb.append("$k: $v\r\n")
                        }
                        sb.append("\r\n")
                        out.write(sb.toString().toByteArray(Charsets.ISO_8859_1))
                        out.write(resp.body)
                        out.flush()
                    }
                } catch (_: Throwable) {
                }
            }
        }

        override fun close() {
            running.set(false)
            runCatching { socket.close() }
            worker.join(2_000)
        }
    }

    private data class MockHttpResponse(
        val status: Int,
        val reason: String = "OK",
        val headers: Map<String, String> = emptyMap(),
        val body: ByteArray = ByteArray(0),
    )

    private fun manifestJson(
        version: String,
        apkUrl: String,
        apkBytes: ByteArray,
        sha256: String = GitHubUpdater.sha256Hex(apkBytes),
        notes: String = "Release notes for $version",
    ): ByteArray = """
        {
          "version": "$version",
          "tag": "v$version",
          "html_url": "https://github.com/LitrumCoder/Bridge/releases/tag/v$version",
          "notes": "$notes",
          "assets": [
            {
              "name": "bridge-v$version-android.apk",
              "url": "$apkUrl",
              "size": ${apkBytes.size},
              "sha256": "$sha256"
            }
          ]
        }
    """.trimIndent().toByteArray(Charsets.UTF_8)

    @Test
    fun semverComparisonHandlesPrereleaseAndTagPrefix() {
        assertTrue(GitHubUpdater.isNewerVersion("0.1.0", "v0.2.0"))
        assertTrue(GitHubUpdater.isNewerVersion("0.2.0-beta.1", "0.2.0"))
        assertTrue(GitHubUpdater.isNewerVersion("0.2.0-alpha.1", "0.2.0-beta.1"))
        assertFalse(GitHubUpdater.isNewerVersion("0.2.0", "0.2.0"))
        assertFalse(GitHubUpdater.isNewerVersion("0.2.0", "0.1.9"))
        assertFalse(GitHubUpdater.isNewerVersion("0.1.0", "invalid"))
        assertTrue(GitHubUpdater.isVersionSkipped("0.2.0", "v0.2.0"))
        assertFalse(GitHubUpdater.isVersionSkipped("0.2.1", "0.2.0"))
    }

    @Test
    fun urlAllowlistRejectsHttpAndForeignHosts() {
        assertTrue(
            GitHubUpdater.isAllowedDownloadUrl(
                "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json",
            ),
        )
        assertTrue(
            GitHubUpdater.isAllowedDownloadUrl(
                "https://objects.githubusercontent.com/some/path/bridge.apk",
            ),
        )
        assertTrue(
            GitHubUpdater.isAllowedDownloadUrl(
                "https://release-assets.githubusercontent.com/some/path/bridge.apk",
            ),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("http://github.com/LitrumCoder/Bridge/releases"),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("https://evil.example/bridge.apk"),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("https://user:pass@github.com/bridge.apk"),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("https://github.com:8443/bridge.apk"),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("https://evil.example\\@github.com/bridge.apk"),
        )
        assertFalse(GitHubUpdater.isSafeAssetName("."))
        assertFalse(GitHubUpdater.isSafeAssetName("bad\nname.apk"))
    }

    @Test
    fun parsesManifestAndSelectsApk() {
        val hash = "a".repeat(64)
        val json = """
            {
              "version": "0.2.0",
              "tag": "v0.2.0",
              "html_url": "https://github.com/LitrumCoder/Bridge/releases/tag/v0.2.0",
              "notes": "Auto-update release",
              "assets": [
                {
                  "name": "Bridge_0.2.0_x64-setup.exe",
                  "url": "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_x64-setup.exe",
                  "size": 1024,
                  "sha256": "$hash"
                },
                {
                  "name": "bridge-v0.2.0-android.apk",
                  "url": "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/bridge-v0.2.0-android.apk",
                  "size": 2048,
                  "sha256": "$hash"
                }
              ]
            }
        """.trimIndent()
        val manifest = GitHubUpdater.parseManifestJson(json)
        assertNotNull(manifest)
        assertEquals("0.2.0", manifest!!.version)
        val apk = GitHubUpdater.selectApkAsset(manifest.assets)
        assertNotNull(apk)
        assertEquals("bridge-v0.2.0-android.apk", apk!!.name)
        assertEquals(2048L, apk.size)
        assertFalse(GitHubUpdater.isSafeAssetName("../evil.apk"))
        assertTrue(GitHubUpdater.isSafeAssetName(apk.name))
    }

    @Test
    fun sha256AndCacheCleanupPreserveActivePartFiles() {
        val dir = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-test-").toFile()
        try {
            val oldDir = File(dir, "0.1.0").apply { mkdirs() }
            File(oldDir, "old.apk").writeText("old")
            val newDir = File(dir, "0.2.0").apply { mkdirs() }
            val newApk = File(newDir, "new.apk").apply { writeBytes("abc".toByteArray()) }
            File(newDir, "new.apk.part").writeText("stale-partial-next-to-completed")
            val resumeDir = File(dir, "0.3.0").apply { mkdirs() }
            val activePart = File(resumeDir, "future.apk.part").apply { writeText("in-progress") }

            assertEquals(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                GitHubUpdater.fileSha256Hex(newApk),
            )
            GitHubUpdater.cleanupOldCache(dir, "0.1.0")
            assertFalse(oldDir.exists())
            assertFalse(File(newDir, "new.apk.part").exists())
            assertTrue(newApk.exists())
            assertTrue(activePart.exists())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun rangeResume206AppendsRemainderAndVerifiesFullSha256() {
        val payload = ByteArray(128 * 1024) { idx -> (idx * 31 + 7).toByte() }
        val splitOffset = 40 * 1024
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-206-").toFile()
        val versionDir = File(cacheRoot, "0.2.0").apply { mkdirs() }
        val partFile = File(versionDir, "bridge-v0.2.0-android.apk.part")
        partFile.writeBytes(payload.copyOfRange(0, splitOffset))

        lateinit var server: MockHttpServer
        server = MockHttpServer { path, headers ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${server.baseUrl}/bridge.apk", payload),
                )

                "/bridge.apk" -> {
                    val range = headers["range"]
                    if (range != "bytes=$splitOffset-") {
                        MockHttpResponse(400, "Bad Request")
                    } else {
                        val tail = payload.copyOfRange(splitOffset, payload.size)
                        MockHttpResponse(
                            status = 206,
                            reason = "Partial Content",
                            headers = mapOf(
                                "Content-Range" to "bytes $splitOffset-${payload.size - 1}/${payload.size}",
                            ),
                            body = tail,
                        )
                    }
                }

                else -> MockHttpResponse(404, "Not Found")
            }
        }

        val updates = mutableListOf<UiUpdateStatus>()
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.1.0",
                manifestUrl = "${server.baseUrl}/update.json",
                urlValidator = { it.startsWith(server.baseUrl) },
                onProgress = { updates += it },
            )
            assertTrue("Expected Ready, got $res", res is UiUpdateStatus.Ready)
            val ready = res as UiUpdateStatus.Ready
            assertEquals("0.2.0", ready.version)
            assertEquals("Release notes for 0.2.0", ready.notes)
            assertArrayEquals(payload, File(ready.apkPath).readBytes())
            assertFalse(partFile.exists())
            assertTrue(updates.any { it is UiUpdateStatus.Downloading && it.resumed })
            val apkReqHeaders = server.requests.first { it.first == "/bridge.apk" }.second
            assertEquals("bytes=$splitOffset-", apkReqHeaders["range"])
        } finally {
            server.close()
            cacheRoot.deleteRecursively()
        }
    }

    @Test
    fun rangeFallbackOn200And416CompletesCleanly() {
        val payload = ByteArray(32 * 1024) { idx -> (idx xor 0x5A).toByte() }
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-fallback-").toFile()

        // Case A: Server ignores Range and responds 200 OK with full file.
        val dir200 = File(cacheRoot, "case200")
        File(dir200, "0.2.0").apply { mkdirs() }
        File(dir200, "0.2.0/bridge-v0.2.0-android.apk.part").writeBytes(ByteArray(1024) { 0x11 })

        lateinit var srv200: MockHttpServer
        srv200 = MockHttpServer { path, _ ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${srv200.baseUrl}/bridge.apk", payload),
                )

                "/bridge.apk" -> MockHttpResponse(status = 200, body = payload)
                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = dir200,
                currentVersion = "0.1.0",
                manifestUrl = "${srv200.baseUrl}/update.json",
                urlValidator = { it.startsWith(srv200.baseUrl) },
                onProgress = {},
            )
            assertTrue("Expected Ready on 200 fallback, got $res", res is UiUpdateStatus.Ready)
            assertArrayEquals(payload, File((res as UiUpdateStatus.Ready).apkPath).readBytes())
        } finally {
            srv200.close()
        }

        // Case B: Server returns 416 Range Not Satisfiable on Range request -> client retries from 0.
        val dir416 = File(cacheRoot, "case416")
        File(dir416, "0.2.0").apply { mkdirs() }
        File(dir416, "0.2.0/bridge-v0.2.0-android.apk.part").writeBytes(ByteArray(512) { 0x22 })

        lateinit var srv416: MockHttpServer
        srv416 = MockHttpServer { path, headers ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${srv416.baseUrl}/bridge.apk", payload),
                )

                "/bridge.apk" -> if (headers.containsKey("range")) {
                    MockHttpResponse(status = 416, reason = "Range Not Satisfiable")
                } else {
                    MockHttpResponse(status = 200, body = payload)
                }

                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = dir416,
                currentVersion = "0.1.0",
                manifestUrl = "${srv416.baseUrl}/update.json",
                urlValidator = { it.startsWith(srv416.baseUrl) },
                onProgress = {},
            )
            assertTrue("Expected Ready on 416 fallback, got $res", res is UiUpdateStatus.Ready)
            assertArrayEquals(payload, File((res as UiUpdateStatus.Ready).apkPath).readBytes())
            val apkHits = srv416.requests.count { it.first == "/bridge.apk" }
            assertEquals(2, apkHits)
        } finally {
            srv416.close()
            cacheRoot.deleteRecursively()
        }
    }

    @Test
    fun sha256MismatchDeletesPartAndReportsError() {
        val payload = "real-apk-bytes".toByteArray()
        val wrongHash = "f".repeat(64)
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-sha-").toFile()

        lateinit var server: MockHttpServer
        server = MockHttpServer { path, _ ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${server.baseUrl}/bridge.apk", payload, sha256 = wrongHash),
                )

                "/bridge.apk" -> MockHttpResponse(status = 200, body = payload)
                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.1.0",
                manifestUrl = "${server.baseUrl}/update.json",
                urlValidator = { it.startsWith(server.baseUrl) },
                onProgress = {},
            )
            assertTrue("Expected Error, got $res", res is UiUpdateStatus.Error)
            assertTrue((res as UiUpdateStatus.Error).message.contains("SHA-256"))
            assertFalse(File(cacheRoot, "0.2.0/bridge-v0.2.0-android.apk.part").exists())
        } finally {
            server.close()
            cacheRoot.deleteRecursively()
        }
    }

    @Test
    fun redirectAllowlistBlocksDisallowedRedirectTarget() {
        val payload = "apk".toByteArray()
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-redir-").toFile()

        lateinit var server: MockHttpServer
        server = MockHttpServer { path, _ ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${server.baseUrl}/redirect", payload),
                )

                "/redirect" -> MockHttpResponse(
                    status = 302,
                    reason = "Found",
                    headers = mapOf("Location" to "https://evil.example/hijack.apk"),
                )

                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.1.0",
                manifestUrl = "${server.baseUrl}/update.json",
                urlValidator = { it.startsWith(server.baseUrl) || GitHubUpdater.isAllowedDownloadUrl(it) },
                onProgress = {},
            )
            assertTrue("Expected Error on disallowed redirect, got $res", res is UiUpdateStatus.Error)
            assertTrue((res as UiUpdateStatus.Error).message.contains("Disallowed"))
        } finally {
            server.close()
            cacheRoot.deleteRecursively()
        }
    }

    @Test
    fun skipVersionIsRespectedOnAutoCheckAndBypassedOnManualCheck() {
        val payload = "apk-v030".toByteArray()
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-skip-").toFile()

        lateinit var server: MockHttpServer
        server = MockHttpServer { path, _ ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.3.0", "${server.baseUrl}/bridge.apk", payload),
                )

                "/bridge.apk" -> MockHttpResponse(status = 200, body = payload)
                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val skipped = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.2.0",
                manifestUrl = "${server.baseUrl}/update.json",
                skippedVersion = "0.3.0",
                ignoreSkipped = false,
                urlValidator = { it.startsWith(server.baseUrl) },
                onProgress = {},
            )
            assertEquals(UiUpdateStatus.Skipped("0.3.0"), skipped)
            assertEquals(0, server.requests.count { it.first == "/bridge.apk" })

            val forced = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.2.0",
                manifestUrl = "${server.baseUrl}/update.json",
                skippedVersion = "0.3.0",
                ignoreSkipped = true,
                urlValidator = { it.startsWith(server.baseUrl) },
                onProgress = {},
            )
            assertTrue(forced is UiUpdateStatus.Ready)
        } finally {
            server.close()
            cacheRoot.deleteRecursively()
        }
    }

    @Test
    fun signingCertificateVerificationMatchesAndRejectsMismatches() {
        val prodCert = GitHubUpdater.signingCertDigests(listOf("BRIDGE-RELEASE-CERT-V1".toByteArray()))
        val sameCert = GitHubUpdater.signingCertDigests(listOf("BRIDGE-RELEASE-CERT-V1".toByteArray()))
        val rotatedWithHistory = GitHubUpdater.signingCertDigests(
            listOf("BRIDGE-RELEASE-CERT-V2".toByteArray(), "BRIDGE-RELEASE-CERT-V1".toByteArray()),
        )
        val debugCert = GitHubUpdater.signingCertDigests(listOf("UNTRUSTED-DEBUG-CERT".toByteArray()))

        assertTrue(GitHubUpdater.verifyApkSigningCertificatesMatch(prodCert, sameCert).isSuccess)
        assertTrue(GitHubUpdater.verifyApkSigningCertificatesMatch(prodCert, rotatedWithHistory).isSuccess)

        val mismatch = GitHubUpdater.verifyApkSigningCertificatesMatch(prodCert, debugCert)
        assertTrue(mismatch.isFailure)
        assertTrue(mismatch.exceptionOrNull()?.message?.contains("signing certificate mismatch", ignoreCase = true) == true)

        assertTrue(GitHubUpdater.verifyApkSigningCertificatesMatch(emptySet(), sameCert).isFailure)
        assertTrue(GitHubUpdater.verifyApkSigningCertificatesMatch(prodCert, emptySet()).isFailure)

        // Package name must match installed package even if signing certificate matches.
        assertTrue(
            GitHubUpdater.verifyArchivePackageAndSigningCerts("io.bridge.app", "io.bridge.app", prodCert, sameCert).isSuccess,
        )
        val wrongPkg = GitHubUpdater.verifyArchivePackageAndSigningCerts("io.bridge.app", "com.evil.clone", prodCert, sameCert)
        assertTrue(wrongPkg.isFailure)
        assertTrue(wrongPkg.exceptionOrNull()?.message?.contains("package name mismatch", ignoreCase = true) == true)
    }

    @Test
    fun range206MismatchedTotalRestartsFromZeroAndVerifiesSha256() {
        val payload = ByteArray(16 * 1024) { idx -> (idx * 17 + 3).toByte() }
        val cacheRoot = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-total-").toFile()
        File(cacheRoot, "0.2.0").apply { mkdirs() }
        File(cacheRoot, "0.2.0/bridge-v0.2.0-android.apk.part").writeBytes(payload.copyOfRange(0, 1024))

        lateinit var server: MockHttpServer
        server = MockHttpServer { path, headers ->
            when (path) {
                "/update.json" -> MockHttpResponse(
                    status = 200,
                    body = manifestJson("0.2.0", "${server.baseUrl}/bridge.apk", payload),
                )

                "/bridge.apk" -> if (headers.containsKey("range")) {
                    // Server reports mismatched total size -> must discard .part and restart from 0.
                    MockHttpResponse(
                        status = 206,
                        reason = "Partial Content",
                        headers = mapOf("Content-Range" to "bytes 1024-2047/99999"),
                        body = ByteArray(1024),
                    )
                } else {
                    MockHttpResponse(status = 200, body = payload)
                }

                else -> MockHttpResponse(404, "Not Found")
            }
        }
        try {
            val res = GitHubUpdater.checkAndDownloadFromDir(
                cacheRoot = cacheRoot,
                currentVersion = "0.1.0",
                manifestUrl = "${server.baseUrl}/update.json",
                urlValidator = { it.startsWith(server.baseUrl) },
                onProgress = {},
            )
            assertTrue("Expected Ready after Content-Range total mismatch fallback, got $res", res is UiUpdateStatus.Ready)
            assertArrayEquals(payload, File((res as UiUpdateStatus.Ready).apkPath).readBytes())
            assertEquals(2, server.requests.count { it.first == "/bridge.apk" })
        } finally {
            server.close()
            cacheRoot.deleteRecursively()
        }
    }
}
