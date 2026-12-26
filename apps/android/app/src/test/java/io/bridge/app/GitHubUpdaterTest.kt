package io.bridge.app

import io.bridge.app.update.GitHubUpdater
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class GitHubUpdaterTest {
    @Test
    fun semverComparisonHandlesPrereleaseAndTagPrefix() {
        assertTrue(GitHubUpdater.isNewerVersion("0.1.0", "v0.2.0"))
        assertTrue(GitHubUpdater.isNewerVersion("0.2.0-beta.1", "0.2.0"))
        assertTrue(GitHubUpdater.isNewerVersion("0.2.0-alpha.1", "0.2.0-beta.1"))
        assertFalse(GitHubUpdater.isNewerVersion("0.2.0", "0.2.0"))
        assertFalse(GitHubUpdater.isNewerVersion("0.2.0", "0.1.9"))
        assertFalse(GitHubUpdater.isNewerVersion("0.1.0", "invalid"))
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
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("http://github.com/LitrumCoder/Bridge/releases"),
        )
        assertFalse(
            GitHubUpdater.isAllowedDownloadUrl("https://evil.example/bridge.apk"),
        )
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
    fun sha256AndCacheCleanupWork() {
        val dir = kotlin.io.path.createTempDirectory(prefix = "bridge-upd-test-").toFile()
        try {
            val oldDir = File(dir, "0.1.0").apply { mkdirs() }
            File(oldDir, "old.apk").writeText("old")
            val newDir = File(dir, "0.2.0").apply { mkdirs() }
            val newApk = File(newDir, "new.apk").apply { writeBytes("abc".toByteArray()) }
            File(newDir, "new.apk.part").writeText("partial")

            assertEquals(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                GitHubUpdater.fileSha256Hex(newApk),
            )
            GitHubUpdater.cleanupOldCache(dir, "0.1.0")
            assertFalse(oldDir.exists())
            assertFalse(File(newDir, "new.apk.part").exists())
            assertTrue(newApk.exists())
        } finally {
            dir.deleteRecursively()
        }
    }
}
