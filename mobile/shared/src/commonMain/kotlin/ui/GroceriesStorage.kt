package ui

/**
 * Platform persistence for the local CRDT snapshot and shared-list invite.
 *
 * Android points this at the app's files directory from `MainActivity` before
 * Compose starts; iOS resolves the app Documents directory on its own.
 */
expect fun configureGroceriesStorage(dir: String)

expect fun loadSnapshot(): ByteArray?

expect fun saveSnapshot(bytes: ByteArray)

expect fun loadInvite(): String?

expect fun saveInvite(code: String)
