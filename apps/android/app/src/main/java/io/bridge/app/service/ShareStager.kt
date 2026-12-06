package io.bridge.app.service

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.util.UUID

object ShareStager {
    fun stageUris(context: Context, uris: List<Uri>): List<File> {
        if (uris.isEmpty()) return emptyList()
        val batchDir = File(context.cacheDir, "share/${UUID.randomUUID()}").apply { mkdirs() }
        val staged = mutableListOf<File>()
        val usedNames = mutableSetOf<String>()

        for (uri in uris) {
            val rawName = queryDisplayName(context, uri) ?: "shared_file"
            val safeName = SafNamePolicy.uniqueName(rawName, usedNames)
            usedNames += safeName
            val dest = File(batchDir, safeName)
            val copied = runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    dest.outputStream().use { output ->
                        input.copyTo(output)
                    }
                    true
                } ?: false
            }.getOrDefault(false)
            if (copied) {
                staged += dest
            } else {
                dest.delete()
            }
        }
        return staged
    }

    private fun queryDisplayName(context: Context, uri: Uri): String? {
        if (uri.scheme == "file") {
            return uri.lastPathSegment
        }
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) {
                        val name = cursor.getString(idx)
                        if (!name.isNullOrBlank()) return name
                    }
                }
            }
        return uri.lastPathSegment
    }
}
