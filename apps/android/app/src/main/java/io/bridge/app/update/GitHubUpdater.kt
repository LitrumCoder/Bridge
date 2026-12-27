package io.bridge.app.update

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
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

internal data class ContentRangeInfo(
    val start: Long,
    val end: Long,
    val total: Long?,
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
    private const val MAX_ASSET_BYTES = 512L * 1024L * 1024L
    private const val PROGRESS_INTERVAL_MS = 200L
    private val SEMVER_REGEX = Regex("""^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$""")
    private val SHA256_REGEX = Regex("""^[0-9a-f]{64}$""")
    private val CONTENT_RANGE_REGEX = Regex("""^bytes\s+(\d+)-(\d+)/(\d+|\*)$""", RegexOption.IGNORE_CASE)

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

    fun isVersionSkipped(candidate: String, skippedVersion: String?): Boolean {
        if (skippedVersion.isNullOrBlank()) return false
        val cand = parseVersion(candidate)
        val skip = parseVersion(skippedVersion)
        return if (cand != null && skip != null) {
            cand == skip
        } else {
            candidate.trim().removePrefix("v") == skippedVersion.trim().removePrefix("v")
        }
    }

    fun normalizeSha256(raw: String): String? {
        val normalized = raw.trim().lowercase()
        return normalized.takeIf { SHA256_REGEX.matches(it) }
    }

    fun isSafeAssetName(name: String): Boolean =
        name.isNotBlank() &&
            name != "." &&
            name != ".." &&
            !name.contains('/') &&
            !name.contains('\\') &&
            !name.contains("..") &&
            !name.contains('\u0000') &&
            name.none { it.isISOControl() }

    fun isAllowedDownloadUrl(rawUrl: String): Boolean {
        val uri = runCatching { URI(rawUrl) }.getOrNull() ?: return false
        if (uri.userInfo != null) return false
        val host = uri.host?.lowercase() ?: return false
        if (uri.scheme?.lowercase() != "https" || !ALLOWED_HOSTS.contains(host)) return false
        if (uri.port != -1 && uri.port != 443) return false
        // Guard against Java URI vs URL parser differentials (e.g. backslash/userinfo tricks).
        val parsedUrl = runCatching { URL(rawUrl) }.getOrNull() ?: return false
        if (parsedUrl.protocol.lowercase() != "https") return false
        if (parsedUrl.userInfo != null) return false
        if (parsedUrl.host.lowercase() != host) return false
        if (parsedUrl.port != -1 && parsedUrl.port != 443) return false
        return true
    }

    internal fun parseContentRange(header: String?): ContentRangeInfo? {
        if (header.isNullOrBlank()) return null
        val m = CONTENT_RANGE_REGEX.matchEntire(header.trim()) ?: return null
        val start = m.groupValues[1].toLongOrNull() ?: return null
        val end = m.groupValues[2].toLongOrNull() ?: return null
        val total = m.groupValues[3].takeIf { it != "*" }?.toLongOrNull()
        if (start < 0L || end < start) return null
        return ContentRangeInfo(start, end, total)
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

    fun sha256Hex(bytes: ByteArray): String {
        val md = MessageDigest.getInstance("SHA-256")
        return md.digest(bytes).joinToString("") { "%02x".format(it) }
    }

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

    fun signingCertDigests(rawCertificates: List<ByteArray>): Set<String> =
        rawCertificates
            .filter { it.isNotEmpty() }
            .map { sha256Hex(it) }
            .toSet()

    /**
     * Pure certificate-matching check executed before launching Android's APK installer.
     * Succeeds when installed app and downloaded APK share at least one signing certificate digest.
     */
    fun verifyApkSigningCertificatesMatch(
        installedCertDigests: Set<String>,
        downloadedCertDigests: Set<String>,
    ): Result<Unit> {
        if (installedCertDigests.isEmpty()) {
            return Result.failure(
                SecurityException("Cannot read signing certificate of the installed Bridge app"),
            )
        }
        if (downloadedCertDigests.isEmpty()) {
            return Result.failure(
                SecurityException("Downloaded APK does not contain a valid signing certificate"),
            )
        }
        if (installedCertDigests.intersect(downloadedCertDigests).isEmpty()) {
            return Result.failure(
                SecurityException(
                    "APK signing certificate mismatch: this update is signed with a different key. " +
                        "Uninstall the current version before installing this release, or install a build signed with the same key.",
                ),
            )
        }
        return Result.success(Unit)
    }

    fun verifyArchivePackageAndSigningCerts(
        installedPackageName: String,
        archivePackageName: String?,
        installedCertDigests: Set<String>,
        downloadedCertDigests: Set<String>,
    ): Result<Unit> {
        if (archivePackageName.isNullOrBlank() || archivePackageName != installedPackageName) {
            return Result.failure(
                SecurityException(
                    "APK package name mismatch: expected $installedPackageName, got ${archivePackageName ?: "<unknown>"}",
                ),
            )
        }
        return verifyApkSigningCertificatesMatch(installedCertDigests, downloadedCertDigests)
    }

    fun verifyApkSigningCertificates(context: Context, apkFile: File): Result<Unit> {
        val installed = extractInstalledSigningCertDigests(context)
        val archiveInfo = extractArchivePackageInfo(context, apkFile)
        val archive = signingCertDigests(rawSigningCertificates(archiveInfo))
        return verifyArchivePackageAndSigningCerts(
            installedPackageName = context.packageName,
            archivePackageName = archiveInfo?.packageName,
            installedCertDigests = installed,
            downloadedCertDigests = archive,
        )
    }

    fun canInstallPackages(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            runCatching { context.packageManager.canRequestPackageInstalls() }.getOrDefault(false)
        } else {
            true
        }

    fun buildUnknownSourcesSettingsIntent(packageName: String): Intent =
        Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:$packageName"),
        ).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }

    /**
     * Cleans up obsolete cached releases while preserving non-empty in-progress `.part` files
     * of newer versions (when the final `.apk` is not yet completed) so HTTP Range resume works.
     */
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
                        val completedTarget = File(entry, child.name.removeSuffix(".part"))
                        if (completedTarget.isFile || child.length() <= 0L) {
                            child.delete()
                        }
                    }
                }
            }
        }
    }

    internal fun openAllowedConnection(
        initialUrl: String,
        rangeStart: Long? = null,
        urlValidator: (String) -> Boolean = ::isAllowedDownloadUrl,
    ): HttpURLConnection {
        var current = initialUrl
        repeat(MAX_REDIRECTS) {
            if (!urlValidator(current)) {
                throw SecurityException("Disallowed update URL host: $current")
            }
            val conn = (URL(current).openConnection() as HttpURLConnection).apply {
                instanceFollowRedirects = false
                connectTimeout = 15_000
                readTimeout = 30_000
                setRequestProperty("User-Agent", "BridgeAndroid")
                if (rangeStart != null && rangeStart > 0L) {
                    setRequestProperty("Range", "bytes=$rangeStart-")
                }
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
        skippedVersion: String? = null,
        ignoreSkipped: Boolean = false,
        onProgress: (UiUpdateStatus) -> Unit,
    ): UiUpdateStatus = checkAndDownloadFromDir(
        cacheRoot = File(context.cacheDir, "updates"),
        currentVersion = currentVersion,
        manifestUrl = DEFAULT_MANIFEST_URL,
        skippedVersion = skippedVersion,
        ignoreSkipped = ignoreSkipped,
        silentErrors = silentErrors,
        urlValidator = ::isAllowedDownloadUrl,
        onProgress = onProgress,
    )

    internal fun checkAndDownloadFromDir(
        cacheRoot: File,
        currentVersion: String,
        manifestUrl: String = DEFAULT_MANIFEST_URL,
        skippedVersion: String? = null,
        ignoreSkipped: Boolean = false,
        silentErrors: Boolean = false,
        urlValidator: (String) -> Boolean = ::isAllowedDownloadUrl,
        onProgress: (UiUpdateStatus) -> Unit,
    ): UiUpdateStatus {
        cleanupOldCache(cacheRoot, currentVersion)
        onProgress(UiUpdateStatus.Checking)
        return try {
            val manifestConn = openAllowedConnection(
                initialUrl = manifestUrl,
                rangeStart = null,
                urlValidator = urlValidator,
            )
            val manifestBody = try {
                if (manifestConn.responseCode !in 200..299) {
                    throw IllegalStateException("Manifest returned HTTP ${manifestConn.responseCode}")
                }
                if (manifestConn.contentLengthLong > MAX_MANIFEST_BYTES.toLong()) {
                    throw IllegalStateException("Update manifest is too large")
                }
                manifestConn.inputStream.use { input ->
                    val out = java.io.ByteArrayOutputStream()
                    val buf = ByteArray(16 * 1024)
                    var total = 0
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        total += n
                        if (total > MAX_MANIFEST_BYTES) {
                            throw IllegalStateException("Update manifest is too large")
                        }
                        out.write(buf, 0, n)
                    }
                    String(out.toByteArray(), Charsets.UTF_8)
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
            if (!ignoreSkipped && isVersionSkipped(manifest.version, skippedVersion)) {
                val st = UiUpdateStatus.Skipped(manifest.version)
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

            val safeVersion = manifest.version.trim().removePrefix("v")
            if (!isSafeAssetName(safeVersion)) {
                throw SecurityException("Unsafe version string in release manifest")
            }
            val versionDir = File(cacheRoot, safeVersion).apply { mkdirs() }
            val finalFile = File(versionDir, asset.name)
            if (finalFile.isFile && runCatching { fileSha256Hex(finalFile) }.getOrNull() == expectedSha) {
                val ready = UiUpdateStatus.Ready(
                    version = safeVersion,
                    apkPath = finalFile.absolutePath,
                    sha256 = expectedSha,
                    notes = manifest.notes,
                )
                onProgress(ready)
                return ready
            }

            val partFile = File(versionDir, "${asset.name}.part")
            downloadWithResume(
                version = safeVersion,
                asset = asset,
                expectedSha = expectedSha,
                partFile = partFile,
                finalFile = finalFile,
                urlValidator = urlValidator,
                onProgress = onProgress,
            )

            val ready = UiUpdateStatus.Ready(
                version = safeVersion,
                apkPath = finalFile.absolutePath,
                sha256 = expectedSha,
                notes = manifest.notes,
            )
            onProgress(ready)
            ready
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

    private fun downloadWithResume(
        version: String,
        asset: UpdateAsset,
        expectedSha: String,
        partFile: File,
        finalFile: File,
        urlValidator: (String) -> Boolean,
        onProgress: (UiUpdateStatus) -> Unit,
    ) {
        var existingBytes = if (partFile.isFile) partFile.length() else 0L
        if (asset.size != null && existingBytes > asset.size) {
            partFile.delete()
            existingBytes = 0L
        }
        if (asset.size != null && existingBytes == asset.size && existingBytes > 0L) {
            if (runCatching { fileSha256Hex(partFile) }.getOrNull() == expectedSha) {
                promotePartFile(partFile, finalFile)
                return
            }
            partFile.delete()
            existingBytes = 0L
        }

        var attemptRangeStart: Long? = existingBytes.takeIf { it > 0L }
        var attempts = 0
        while (attempts < 2) {
            attempts += 1
            val dlConn = openAllowedConnection(
                initialUrl = asset.url,
                rangeStart = attemptRangeStart,
                urlValidator = urlValidator,
            )
            try {
                val code = dlConn.responseCode
                if (code == 416 && attemptRangeStart != null) {
                    // Range Not Satisfiable: discard stale .part and restart from byte 0.
                    partFile.delete()
                    attemptRangeStart = null
                    continue
                }

                val resumeOffset: Long
                val appendMode: Boolean
                val totalBytes: Long?

                when {
                    code == HttpURLConnection.HTTP_PARTIAL && attemptRangeStart != null -> {
                        val cr = parseContentRange(dlConn.getHeaderField("Content-Range"))
                        val totalMismatch = cr != null &&
                            cr.total != null &&
                            (cr.end >= cr.total || (asset.size != null && cr.total != asset.size))
                        if (cr == null || cr.start != attemptRangeStart || totalMismatch) {
                            // Server returned unexpected Content-Range; restart cleanly from 0.
                            partFile.delete()
                            attemptRangeStart = null
                            continue
                        }
                        resumeOffset = attemptRangeStart
                        appendMode = true
                        totalBytes = cr.total
                            ?: asset.size
                            ?: dlConn.contentLengthLong.takeIf { it > 0L }?.let { resumeOffset + it }
                    }

                    code == HttpURLConnection.HTTP_OK -> {
                        // Server ignored Range or this is a fresh full download.
                        resumeOffset = 0L
                        appendMode = false
                        totalBytes = asset.size ?: dlConn.contentLengthLong.takeIf { it > 0L }
                    }

                    else -> throw IllegalStateException("Download returned HTTP $code")
                }

                var downloaded = resumeOffset
                onProgress(
                    UiUpdateStatus.Downloading(
                        version = version,
                        downloaded = downloaded,
                        total = totalBytes,
                        resumed = appendMode && resumeOffset > 0L,
                    ),
                )

                if (asset.size != null && asset.size > MAX_ASSET_BYTES) {
                    throw SecurityException("APK asset size exceeds safety limit")
                }
                val maxAllowedBytes = asset.size?.coerceAtMost(MAX_ASSET_BYTES) ?: MAX_ASSET_BYTES

                var lastEmit = System.currentTimeMillis()
                dlConn.inputStream.use { input ->
                    FileOutputStream(partFile, appendMode).use { output ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            downloaded += n
                            if (downloaded > maxAllowedBytes) {
                                partFile.delete()
                                throw SecurityException("Downloaded APK exceeded expected size limit")
                            }
                            output.write(buf, 0, n)
                            val now = System.currentTimeMillis()
                            if (now - lastEmit >= PROGRESS_INTERVAL_MS) {
                                lastEmit = now
                                onProgress(
                                    UiUpdateStatus.Downloading(
                                        version = version,
                                        downloaded = downloaded,
                                        total = totalBytes,
                                        resumed = appendMode && resumeOffset > 0L,
                                    ),
                                )
                            }
                        }
                        output.fd.sync()
                    }
                }

                onProgress(
                    UiUpdateStatus.Downloading(
                        version = version,
                        downloaded = downloaded,
                        total = totalBytes ?: downloaded,
                        resumed = appendMode && resumeOffset > 0L,
                    ),
                )

                // Always verify full-file SHA-256 across byte 0..EOF after download/resume.
                val actualSha = fileSha256Hex(partFile)
                if (actualSha != expectedSha) {
                    partFile.delete()
                    throw SecurityException("SHA-256 verification failed; APK discarded")
                }
                promotePartFile(partFile, finalFile)
                return
            } finally {
                dlConn.disconnect()
            }
        }
        throw IllegalStateException("Failed to complete resumable APK download")
    }

    private fun promotePartFile(partFile: File, finalFile: File) {
        if (finalFile.exists()) {
            finalFile.delete()
        }
        if (!partFile.renameTo(finalFile)) {
            partFile.copyTo(finalFile, overwrite = true)
            partFile.delete()
        }
    }

    private fun extractInstalledSigningCertDigests(context: Context): Set<String> {
        val pm = context.packageManager
        val info = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.getPackageInfo(
                    context.packageName,
                    PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong()),
                )
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                @Suppress("DEPRECATION")
                pm.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
            } else {
                @Suppress("DEPRECATION")
                pm.getPackageInfo(context.packageName, PackageManager.GET_SIGNATURES)
            }
        }.getOrNull()
        return signingCertDigests(rawSigningCertificates(info))
    }

    private fun extractArchivePackageInfo(context: Context, apkFile: File): PackageInfo? {
        val pm = context.packageManager
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.getPackageArchiveInfo(
                    apkFile.absolutePath,
                    PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong()),
                )
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                @Suppress("DEPRECATION")
                pm.getPackageArchiveInfo(apkFile.absolutePath, PackageManager.GET_SIGNING_CERTIFICATES)
            } else {
                @Suppress("DEPRECATION")
                pm.getPackageArchiveInfo(apkFile.absolutePath, PackageManager.GET_SIGNATURES)
            }
        }.getOrNull()
    }

    private fun rawSigningCertificates(info: PackageInfo?): List<ByteArray> {
        if (info == null) return emptyList()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val signingInfo = info.signingInfo
            if (signingInfo != null) {
                val certs = buildList {
                    signingInfo.apkContentsSigners?.forEach { add(it.toByteArray()) }
                    signingInfo.signingCertificateHistory?.forEach { add(it.toByteArray()) }
                }
                if (certs.isNotEmpty()) return certs
            }
        }
        @Suppress("DEPRECATION")
        return info.signatures?.map { it.toByteArray() }.orEmpty()
    }

    /**
     * Verifies SHA-256 and signing certificate compatibility, then opens the system APK installer.
     * Returns false if Android first requires granting "Install unknown apps" permission.
     */
    fun launchApkInstall(activity: Activity, apkFile: File, expectedSha256: String): Boolean {
        val actual = fileSha256Hex(apkFile)
        if (actual != normalizeSha256(expectedSha256)) {
            throw SecurityException("Cached APK failed SHA-256 verification")
        }
        verifyApkSigningCertificates(activity, apkFile).getOrThrow()

        if (!canInstallPackages(activity)) {
            activity.startActivity(buildUnknownSourcesSettingsIntent(activity.packageName))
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
