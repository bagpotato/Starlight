package io.github.bagpotato.starlight.web

import android.app.DownloadManager
import android.content.Context
import android.net.Uri
import androidx.compose.runtime.mutableStateMapOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

data class DownloadStatus(val state: State, val bytes: Long, val total: Long, val localUri: Uri?) {
    enum class State { RUNNING, DONE, FAILED, GONE }
    val progress: Float get() = if (total > 0) (bytes.toFloat() / total).coerceIn(0f, 1f) else 0f
}

/** Reads DownloadManager progress for the downloads Starlight started. */
class DownloadTracker(context: Context) {
    private val dm = context.getSystemService(DownloadManager::class.java)
    val status = mutableStateMapOf<Long, DownloadStatus>()

    val inProgress: Int get() = status.values.count { it.state == DownloadStatus.State.RUNNING }

    /** Refreshes [ids]; returns true while any is still running. */
    suspend fun poll(ids: List<Long>): Boolean = withContext(Dispatchers.IO) {
        if (ids.isEmpty()) return@withContext false
        val found = HashMap<Long, DownloadStatus>()
        dm.query(DownloadManager.Query().setFilterById(*ids.toLongArray()))?.use { c ->
            val idCol = c.getColumnIndexOrThrow(DownloadManager.COLUMN_ID)
            val stCol = c.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)
            val soFar = c.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR)
            val total = c.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES)
            while (c.moveToNext()) {
                val id = c.getLong(idCol)
                val state = when (c.getInt(stCol)) {
                    DownloadManager.STATUS_SUCCESSFUL -> DownloadStatus.State.DONE
                    DownloadManager.STATUS_FAILED -> DownloadStatus.State.FAILED
                    else -> DownloadStatus.State.RUNNING
                }
                val uri = if (state == DownloadStatus.State.DONE) runCatching { dm.getUriForDownloadedFile(id) }.getOrNull() else null
                found[id] = DownloadStatus(state, c.getLong(soFar), c.getLong(total), uri)
            }
        }
        withContext(Dispatchers.Main) {
            ids.forEach { id -> status[id] = found[id] ?: DownloadStatus(DownloadStatus.State.GONE, 0, 0, null) }
        }
        found.values.any { it.state == DownloadStatus.State.RUNNING }
    }
}
