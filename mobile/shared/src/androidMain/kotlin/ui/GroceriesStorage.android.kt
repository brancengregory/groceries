package ui

import java.io.File

private const val SNAPSHOT_FILE = "groceries-snapshot.bin"
private const val INVITE_FILE = "groceries-invite.txt"

@Volatile
private var storageDir: File? = null

actual fun configureGroceriesStorage(dir: String) {
    val configured = File(dir)
    configured.mkdirs()
    storageDir = configured
}

private fun resolveDir(): File =
    storageDir
        ?: File(System.getProperty("user.dir") ?: ".").also { it.mkdirs() }

private fun file(name: String): File = File(resolveDir(), name)

actual fun loadSnapshot(): ByteArray? =
    runCatching {
        val snapshot = file(SNAPSHOT_FILE)
        if (snapshot.isFile) snapshot.readBytes() else null
    }.getOrNull()

actual fun saveSnapshot(bytes: ByteArray) {
    runCatching {
        val dir = resolveDir()
        val target = File(dir, SNAPSHOT_FILE)
        val temp = File(dir, "$SNAPSHOT_FILE.tmp")
        temp.writeBytes(bytes)
        if (!temp.renameTo(target)) {
            target.writeBytes(bytes)
            temp.delete()
        }
    }
}

actual fun loadInvite(): String? =
    runCatching {
        val invite = file(INVITE_FILE)
        if (invite.isFile) invite.readText().trim().takeIf { it.isNotBlank() } else null
    }.getOrNull()

actual fun saveInvite(code: String) {
    runCatching {
        val dir = resolveDir()
        val target = File(dir, INVITE_FILE)
        val temp = File(dir, "$INVITE_FILE.tmp")
        temp.writeText(code.trim())
        if (!temp.renameTo(target)) {
            target.writeText(code.trim())
            temp.delete()
        }
    }
}
