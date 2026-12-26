package io.bridge.app.update

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import io.bridge.app.model.UiUpdateStatus
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.security.MessageDigest

data class UpdateAsset(
    val name: String,
    val url: String,
    val size: Long?,
    val sha256: String,
)

data class UpdateManifest(
    val version: String,
    val tag: String,
    val htmlUrl: String,
    val notes: String,
    val assets: List<UpdateAsset>,
)

object GitHubUpdater {
    const val DEFAULT_MANIFEST_URL =
        "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json"

    private val ALLOWED_HOSTS = setOf(
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    )
    private const val MAX_REDIRECTS = 8
    private const val MAX_MANIFEST_BYTES = 1024 * 1024
    private const val PROGRESS_INTERVAL_MS = 200L
    private val SEMVER_REGEX = Regex("""^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$""")
    private val SHA256_REGEX = Regex("""^[0-9a-f]{64}$""")

    private data class ParsedSemver(
        val major: Int,
        val minor: Int,
        val patch: Int,
        val prerelease: String?,
    ) : Comparable<ParsedSemver> {
        override fun compareTo(other: ParsedSemver): Int {
            if (major != other.major) return major.compareTo(other.major)
            if (minor != other.minor) return minor.compareTo(other.minor)
            if (patch != other.patch) return patch.compareTo(other.patch)
            val a = prerelease
            val b = other.prerelease
            if (a == b) return 0
            if (a == null) return 1
            if (b == null) return -1
            val aParts = a.split('.')
            val bParts = b.split('.')
            val max = maxOf(aParts.size, bParts.size)
            for (i in 0 until max) {
                val ap = aParts.getOrNull(i) ?: return -1
                val bp = bParts.getOrNull(i) ?: return 1
                val ai = ap.toIntOrNull()
                val bi = bp.toIntOrNull()
                val cmp = when {
                    ai != null && bi != null -> ai.compareTo(bi)
                    ai != null -> -1
                    bi != null -> 1
                    else -> ap.compareTo(bp)
                }
                if (cmp != 0) return cmp
            }
            return 0
        }
    }

    private fun parseVersion(raw: String): ParsedSemver? {
        val trimmed = raw.trim().removePrefix("v")
        val m = SEMVER_REGEX.matchEntire(trimmed) ?: return null
        return ParsedSemver(
            major = m.groupValues[1].toIntOrNull() ?: return null,
            minor = m.groupValues[2].toIntOrNull() ?: return null,
            patch = m.groupValues[3].toIntOrNull() ?: return null,
            prerelease = m.groupValues[4].takeIf { it.isNotEmpty() },
        )
    }

    fun isNewerVersion(current: String, candidate: String): Boolean {
        val cur = parseVersion(current) ?: return false
        val cand = parseVersion(candidate) ?: return false
        return cand > cur
    }

    fun normalizeSha256(raw: String): String? {
        val normalized = raw.trim().lowercase()
        return normalized.takeIf { SHA256_REGEX.matches(it) }
    }

    fun isSafeAssetName(name: String): Boolean =
        name.isNotBlank() &&
            !name.contains('/') &&
            !name.contains('\\') &&
            !name.contains("..") &&
            !name.contains('\u0000')

    fun isAllowedDownloadUrl(rawUrl: String): Boolean {
        val uri = runCatching { URI(rawUrl) }.getOrNull() ?: return false
        val host = uri.host?.lowercase() ?: return false
        return uri.scheme?.lowercase() == "https" && ALLOWED_HOSTS.contains(host)
    }

    fun parseManifestJson(json: String): UpdateManifest? {
        return runCatching {
            val obj = JSONObject(json)
            val version = obj.getString("version").trim()
            val tag = obj.optString("tag", "v$version")
            val htmlUrl = obj.optString("html_url", "")
            val notes = obj.optString("notes", "")
            val arr = obj.optJSONArray("assets")
            val assets = mutableListOf<UpdateAsset>()
            if (arr != null) {
                for (i in 0 until arr.length()) {
                    val a = arr.getJSONObject(i)
                    val size = if (a.has("size") && !a.isNull("size")) a.getLong("size") else null
                    assets.add(
                        UpdateAsset(
                            name = a.getString("name"),
                            url = a.getString("url"),
                            size = size,
                            sha256 = a.getString("sha256"),
                        ),
                    )
                }
            }
            UpdateManifest(version, tag, htmlUrl, notes, assets)
        }.getOrNull()
    }

    fun selectApkAsset(assets: List<UpdateAsset>): UpdateAsset? =
        assets.firstOrNull { it.name.lowercase().endsWith(".apk") }

    fun fileSha256Hex(file: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        FileInputStream(file).use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n <= 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    fun cleanupOldCache(cacheRoot: File, currentVersion: String) {
        val current = parseVersion(currentVersion) ?: return
        val entries = cacheRoot.listFiles() ?: return
        for (entry in entries) {
            if (entry.isFile && entry.name.endsWith(".part")) {
                entry.delete()
                continue
            }
            if (!entry.isDirectory) continue
            val ver = parseVersion(entry.name)
            if (ver != null && ver <= current) {
                entry.deleteRecursively()
            } else {
                entry.listFiles()?.forEach { child ->
                    if (child.isFile && child.name.endsWith(".part")) {
                        child.delete()
                    }
                }
            }
        }
    }

    private fun openAllowedConnection(initialUrl: String): HttpURLConnection {
        var current = initialUrl
        repeat(MAX_REDIRECTS) {
            if (!isAllowedDownloadUrl(current)) {
                throw SecurityException("Disallowed update URL host: $current")
            }
            val conn = (URL(current).openConnection() as HttpURLConnection).apply {
                instanceFollowRedirects = false
                connectTimeout = 15_000
                readTimeout = 30_000
                setRequestProperty("User-Agent", "BridgeAndroid")
            }
            val code = conn.responseCode
            if (code in 300..399) {
                val location = conn.getHeaderField("Location")
                conn.disconnect()
                if (location.isNullOrBlank()) {
                    throw IllegalStateException("Redirect missing Location header")
                }
                current = URI(current).resolve(location).toString()
            } else {
                return conn
            }
        }
        throw IllegalStateException("Too many redirects while fetching update")
    }

    fun checkAndDownload(
        context: Context,
        currentVersion: String,
        silentErrors: Boolean,
        onProgress: (UiUpdateStatus) -> Unit,
    ): UiUpdateStatus {
        val cacheRoot = File(context.cacheDir, "updates")
        cleanupOldCache(cacheRoot, currentVersion)
        onProgress(UiUpdateStatus.Checking)
        return try {
            val manifestConn = openAllowedConnection(DEFAULT_MANIFEST_URL)
            val manifestBody = try {
                if (manifestConn.responseCode !in 200..299) {
                    throw IllegalStateException("Manifest returned HTTP ${manifestConn.responseCode}")
                }
                manifestConn.inputStream.use { input ->
                    val bytes = input.readBytes()
                    if (bytes.size > MAX_MANIFEST_BYTES) {
                        throw IllegalStateException("Update manifest is too large")
                    }
                    String(bytes, Charsets.UTF_8)
                }
            } finally {
                manifestConn.disconnect()
            }

            val manifest = parseManifestJson(manifestBody)
                ?: throw IllegalStateException("Invalid update manifest JSON")
            if (!isNewerVersion(currentVersion, manifest.version)) {
                val st = UiUpdateStatus.UpToDate(currentVersion)
                onProgress(st)
                return st
            }
            val asset = selectApkAsset(manifest.assets)
                ?: throw IllegalStateException("No APK asset found in release")
            if (!isSafeAssetName(asset.name)) {
                throw SecurityException("Unsafe asset name in release manifest")
            }
            val expectedSha = normalizeSha256(asset.sha256)
                ?: throw IllegalStateException("Invalid SHA-256 checksum for ${asset.name}")

            val versionDir = File(cacheRoot, manifest.version).apply { mkdirs() }
            val finalFile = File(versionDir, asset.name)
            if (finalFile.isFile && runCatching { fileSha256Hex(finalFile) }.getOrNull() == expectedSha) {
                val ready = UiUpdateStatus.Ready(
                    version = manifest.version,
                    apkPath = finalFile.absolutePath,
                    sha256 = expectedSha,
                    notes = manifest.notes,
                )
                onProgress(ready)
                return ready
            }

            val partFile = File(versionDir, "${asset.name}.part")
            partFile.delete()
            val dlConn = openAllowedConnection(asset.url)
            try {
                if (dlConn.responseCode !in 200..299) {
                    throw IllegalStateException("Download returned HTTP ${dlConn.responseCode}")
                }
                val total = asset.size ?: dlConn.contentLengthLong.takeIf { it > 0L }
                onProgress(UiUpdateStatus.Downloading(manifest.version, 0L, total))
                val md = MessageDigest.getInstance("SHA-256")
                var downloaded = 0L
                var lastEmit = System.currentTimeMillis()
                dlConn.inputStream.use { input ->
                    FileOutputStream(partFile).use { output ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            md.update(buf, 0, n)
                            output.write(buf, 0, n)
                            downloaded += n
                            val now = System.currentTimeMillis()
                            if (now - lastEmit >= PROGRESS_INTERVAL_MS) {
                                lastEmit = now
                                onProgress(UiUpdateStatus.Downloading(manifest.version, downloaded, total))
                            }
                        }
                        output.fd.sync()
                    }
                }
                val actualSha = md.digest().joinToString("") { "%02x".format(it) }
                if (actualSha != expectedSha) {
                    partFile.delete()
                    throw SecurityException("SHA-256 verification failed; APK discarded")
                }
                if (!partFile.renameTo(finalFile)) {
                    partFile.copyTo(finalFile, overwrite = true)
                    partFile.delete()
                }
                val ready = UiUpdateStatus.Ready(
                    version = manifest.version,
                    apkPath = finalFile.absolutePath,
                    sha256 = expectedSha,
                    notes = manifest.notes,
                )
                onProgress(ready)
                ready
            } finally {
                dlConn.disconnect()
            }
        } catch (t: Throwable) {
            val st = if (silentErrors) {
                UiUpdateStatus.Idle
            } else {
                UiUpdateStatus.Error(t.message ?: t.javaClass.simpleName)
            }
            onProgress(st)
            st
        }
    }

    /**
     * Opens the system APK installer for a verified file in cacheDir/updates/.
     * Returns false if Android first requires granting "Install unknown apps" permission.
     */
    fun launchApkInstall(activity: Activity, apkFile: File, expectedSha256: String): Boolean {
        val actual = fileSha256Hex(apkFile)
        if (actual != normalizeSha256(expectedSha256)) {
            throw SecurityException("Cached APK failed SHA-256 verification")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
            !activity.packageManager.canRequestPackageInstalls()
        ) {
            val settingsIntent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${activity.packageName}"),
            ).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            activity.startActivity(settingsIntent)
            return false
        }
        val uri = FileProvider.getUriForFile(
            activity,
            "${activity.packageName}.fileprovider",
            apkFile,
        )
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activity.startActivity(intent)
        return true
    }
}
