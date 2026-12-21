package ui

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import platform.Foundation.NSData
import platform.Foundation.NSDocumentDirectory
import platform.Foundation.NSFileManager
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSUserDomainMask
// NSData's Objective-C categories map to extension functions in platform.Foundation,
// which are only reachable in Kotlin through explicit imports.
import platform.Foundation.create
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.writeToFile
import platform.posix.memcpy

private const val SNAPSHOT_FILE = "groceries-snapshot.bin"
private const val INVITE_FILE = "groceries-invite.txt"

// Shared with the DemoIntents extension (see mobile/ios/App/Demo.entitlements,
// mobile/ios/Intents/DemoIntents.entitlements and AddGroceryItemIntent.swift so
// the app and the intent read and write the same snapshot and invite files).
private const val APP_GROUP_ID = "group.com.example.demokit"

private var configuredDir: String? = null

actual fun configureGroceriesStorage(dir: String) {
    if (dir.isNotBlank()) {
        configuredDir = dir
    }
}

@OptIn(ExperimentalForeignApi::class)
private fun appGroupDir(): String? =
    NSFileManager.defaultManager
        .containerURLForSecurityApplicationGroupIdentifier(APP_GROUP_ID)
        ?.path
        ?.takeIf { it.isNotBlank() }

@OptIn(ExperimentalForeignApi::class)
private fun baseDir(): String? {
    val dir =
        configuredDir
            ?: appGroupDir()
            ?: (NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, true).firstOrNull() as? String)
            ?: return null
    NSFileManager.defaultManager.createDirectoryAtPath(
        dir,
        withIntermediateDirectories = true,
        attributes = null,
        error = null,
    )
    return dir
}

actual fun loadSnapshot(): ByteArray? = readBytes(SNAPSHOT_FILE)

actual fun saveSnapshot(bytes: ByteArray) {
    writeBytes(SNAPSHOT_FILE, bytes)
}

actual fun loadInvite(): String? =
    readBytes(INVITE_FILE)
        ?.decodeToString()
        ?.trim()
        ?.takeIf { it.isNotBlank() }

actual fun saveInvite(code: String) {
    writeBytes(INVITE_FILE, code.trim().encodeToByteArray())
}

@OptIn(ExperimentalForeignApi::class)
private fun readBytes(name: String): ByteArray? =
    try {
        val dir = baseDir() ?: return null
        val data = NSData.dataWithContentsOfFile("$dir/$name") ?: return null
        data.toByteArray()
    } catch (_: Throwable) {
        null
    }

@OptIn(ExperimentalForeignApi::class)
private fun writeBytes(
    name: String,
    bytes: ByteArray,
) {
    try {
        val dir = baseDir() ?: return
        bytes.toNSData().writeToFile("$dir/$name", true)
    } catch (_: Throwable) {
        // Persistence is best-effort; the in-memory list stays usable.
    }
}

@OptIn(ExperimentalForeignApi::class)
private fun NSData.toByteArray(): ByteArray {
    val size = length.toInt()
    if (size == 0) return ByteArray(0)
    val source = bytes ?: return ByteArray(0)
    return ByteArray(size).also { target ->
        target.usePinned { pinned ->
            memcpy(pinned.addressOf(0), source, length)
        }
    }
}

@OptIn(ExperimentalForeignApi::class)
private fun ByteArray.toNSData(): NSData =
    if (isEmpty()) {
        NSData.create(bytes = null, length = 0u)
    } else {
        usePinned { pinned ->
            NSData.create(bytes = pinned.addressOf(0), length = size.toULong())
        }
    }
