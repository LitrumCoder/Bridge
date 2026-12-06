package io.bridge.app.service

import android.content.Context
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.documentfile.provider.DocumentFile
import java.io.File

object SafNamePolicy {
    fun sanitizeSegment(name: String): String {
        val cleaned = name.replace(Regex("[/\\\\:*?\"<>|\\x00-\\x1f]"), "_").trim()
        return if (cleaned.isBlank() || cleaned == "." || cleaned == "..") "file" else cleaned
    }

    fun uniqueName(baseName: String, existing: Set<String>): String {
        val clean = sanitizeSegment(baseName)
        if (!existing.contains(clean)) return clean
        val dot = clean.lastIndexOf('.')
        val stem = if (dot > 0) clean.substring(0, dot) else clean
        val ext = if (dot > 0) clean.substring(dot) else ""
        var idx = 1
        while (true) {
            val candidate = "$stem ($idx)$ext"
            if (!existing.contains(candidate)) return candidate
            idx += 1
        }
    }

    fun relativeSegments(incomingRoot: File, targetFile: File): List<String> {
        val rel = runCatching { targetFile.relativeTo(incomingRoot).path }.getOrElse { targetFile.name }
        return rel.replace('\\', '/')
            .split('/')
            .filter { it.isNotBlank() && it != "." && it != ".." }
            .map(::sanitizeSegment)
            .ifEmpty { listOf(sanitizeSegment(targetFile.name)) }
    }
}

object SafExporter {
    fun exportTransferFiles(
        context: Context,
        treeUriString: String,
        incomingRoot: File,
        savedPaths: List<String>,
    ): Result<Int> {
        if (savedPaths.isEmpty()) return Result.success(0)
        val treeUri = runCatching { Uri.parse(treeUriString) }.getOrElse {
            return Result.failure(it)
        }
        val rootDoc = DocumentFile.fromTreeUri(context, treeUri)
            ?: return Result.failure(IllegalStateException("Selected SAF folder is unavailable"))
        if (!rootDoc.canWrite()) {
            return Result.failure(IllegalStateException("No write permission for selected SAF folder"))
        }

        var exported = 0
        for (rawPath in savedPaths) {
            val src = File(rawPath)
            if (!src.isFile) continue
            val segments = SafNamePolicy.relativeSegments(incomingRoot, src)
            var parent = rootDoc
            for (dirName in segments.dropLast(1)) {
                parent = ensureDirectory(parent, dirName)
                    ?: return Result.failure(IllegalStateException("Cannot create subfolder $dirName"))
            }
            val existingNames = parent.listFiles().mapNotNull { it.name }.toSet()
            val targetName = SafNamePolicy.uniqueName(segments.last(), existingNames)
            val ext = targetName.substringAfterLast('.', "")
            val mime = MimeTypeMap.getSingleton()
                .getMimeTypeFromExtension(ext.lowercase())
                ?: "application/octet-stream"
            val docFile = parent.createFile(mime, targetName)
                ?: return Result.failure(IllegalStateException("Cannot create SAF file $targetName"))

            context.contentResolver.openOutputStream(docFile.uri)?.use { out ->
                src.inputStream().use { input ->
                    input.copyTo(out)
                }
            } ?: return Result.failure(IllegalStateException("Cannot open SAF output stream"))

            exported += 1
            src.delete()
        }
        return Result.success(exported)
    }

    private fun ensureDirectory(parent: DocumentFile, name: String): DocumentFile? {
        val existing = parent.findFile(name)
        if (existing != null && existing.isDirectory) return existing
        return parent.createDirectory(name)
    }
}
