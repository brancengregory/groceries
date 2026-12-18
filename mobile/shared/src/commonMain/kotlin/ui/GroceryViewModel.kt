package ui

import com.example.demokit.GroceryApp
import com.example.demokit.GroceryException
import com.example.demokit.GroceryItemRecord
import com.example.demokit.StoreListener
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext

/**
 * Holds the shared grocery list and drives the Rust-backed [GroceryApp].
 *
 * FFI operations can block on the local CRDT store or the P2P transport, so
 * every command hops to [Dispatchers.Default]. Listener callbacks may arrive
 * from a Rust transport thread; updating the flows directly keeps the UI live
 * without touching the main thread.
 */
class GroceryViewModel(
    private val app: GroceryApp = GroceryAppSession.app,
) {
    private val listener =
        object : StoreListener {
            override fun onItemsChanged(items: List<GroceryItemRecord>) {
                _items.value = items.sortedBy { it.order }
                persistSnapshot()
            }
        }

    private val _items = MutableStateFlow<List<GroceryItemRecord>>(emptyList())
    val items: StateFlow<List<GroceryItemRecord>> = _items.asStateFlow()

    private val _status = MutableStateFlow("Ready")
    val status: StateFlow<String> = _status.asStateFlow()

    private val _error = MutableStateFlow<String?>(null)
    val error: StateFlow<String?> = _error.asStateFlow()

    private val _hostTicket = MutableStateFlow<String?>(null)
    val hostTicket: StateFlow<String?> = _hostTicket.asStateFlow()

    private val _isSyncing = MutableStateFlow(false)
    val isSyncing: StateFlow<Boolean> = _isSyncing.asStateFlow()

    private val _sharedListInvite = MutableStateFlow<String?>(null)
    val sharedListInvite: StateFlow<String?> = _sharedListInvite.asStateFlow()

    init {
        _sharedListInvite.value =
            runCatching { loadInvite() }.getOrNull()?.trim()?.takeIf { it.isNotBlank() }
        try {
            // setListener immediately emits the current list, then pushes every
            // local and remote mutation through onItemsChanged.
            app.setListener(listener)
            _isSyncing.value = app.isSyncing()
        } catch (error: Throwable) {
            _error.value = describe(error)
            _status.value = "Could not open the grocery list"
            _items.value =
                runCatching { app.listItems() }
                    .getOrNull()
                    .orEmpty()
                    .sortedBy { it.order }
        }
    }

    suspend fun addItem(name: String): Boolean =
        mutate("Added \"${name.trim()}\"") { app.addItem(name) }

    suspend fun toggleChecked(id: String): Boolean =
        mutate("Updated item") { app.toggleChecked(id) }

    suspend fun moveItem(
        id: String,
        toIndex: UInt,
    ): Boolean = mutate("Reordered list") { app.moveItem(id, toIndex) }

    suspend fun removeItem(id: String): Boolean =
        mutate("Removed item") { app.removeItem(id) }

    suspend fun useSharedList(invite: String): Boolean =
        withContext(Dispatchers.Default) {
            val code = invite.trim()
            if (code.isEmpty()) {
                _error.value = "Enter a shared-list invite code"
                _status.value = "Shared list invite is empty"
                return@withContext false
            }
            try {
                app.connectSharedList(code)
                runCatching { saveInvite(code) }
                _sharedListInvite.value = code
                _hostTicket.value = null
                _isSyncing.value = app.isSyncing()
                runCatching { _items.value = app.listItems().sortedBy { it.order } }
                persistSnapshot()
                _error.value = null
                _status.value = "Shared list linked"
                true
            } catch (error: Throwable) {
                fail(error)
                false
            }
        }

    suspend fun startHost(): String? =
        withContext(Dispatchers.Default) {
            try {
                val ticket = app.startHost()
                _hostTicket.value = ticket
                _isSyncing.value = app.isSyncing()
                _error.value = null
                _status.value = "Hosting - share this ticket with a peer"
                ticket
            } catch (error: Throwable) {
                fail(error)
                null
            }
        }

    suspend fun joinSession(ticket: String): Boolean =
        withContext(Dispatchers.Default) {
            try {
                app.joinSession(ticket.trim())
                _hostTicket.value = null
                _isSyncing.value = app.isSyncing()
                _error.value = null
                _status.value = "Joined session"
                true
            } catch (error: Throwable) {
                fail(error)
                false
            }
        }

    suspend fun stopSync(): Boolean =
        withContext(Dispatchers.Default) {
            try {
                app.stopSync()
                _hostTicket.value = null
                _isSyncing.value = app.isSyncing()
                _error.value = null
                _status.value = "Sync stopped"
                true
            } catch (error: Throwable) {
                fail(error)
                false
            }
        }

    suspend fun refreshSyncState(): Boolean =
        withContext(Dispatchers.Default) {
            val syncing = runCatching { app.isSyncing() }.getOrDefault(false)
            _isSyncing.value = syncing
            syncing
        }

    fun close() {
        persistSnapshot()
        runCatching { app.clearListener() }
    }

    private suspend fun mutate(
        status: String,
        action: () -> Unit,
    ): Boolean =
        withContext(Dispatchers.Default) {
            try {
                action()
                _items.value = app.listItems().sortedBy { it.order }
                persistSnapshot()
                _error.value = null
                _status.value = status
                true
            } catch (error: Throwable) {
                fail(error)
                false
            }
        }

    private fun persistSnapshot() {
        runCatching { saveSnapshot(app.snapshotBytes()) }
    }

    private fun fail(error: Throwable) {
        val message = describe(error)
        _error.value = message
        _status.value = message
    }

    private fun describe(error: Throwable): String {
        val raw =
            when (error) {
                is GroceryException -> error.message
                else -> error.message ?: error.toString()
            } ?: error.toString()
        return when {
            raw.startsWith("message=") -> raw.removePrefix("message=")
            raw.startsWith("reason=") -> raw.removePrefix("reason=")
            else -> raw
        }.ifBlank { "Unexpected error" }
    }
}
