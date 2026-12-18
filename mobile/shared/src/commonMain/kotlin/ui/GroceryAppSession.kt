package ui

import com.example.demokit.GroceryApp
import com.example.demokit.openLocalGroceryApp
import com.example.demokit.openSharedListGroceryApp

internal fun openPersistedGroceryApp(): GroceryApp {
    val snapshot = runCatching { loadSnapshot() }.getOrNull()
    val invite = runCatching { loadInvite() }.getOrNull()?.trim().takeUnless { it.isNullOrBlank() }
    return try {
        if (invite != null) {
            openSharedListGroceryApp(invite, snapshot)
        } else {
            openLocalGroceryApp(snapshot)
        }
    } catch (_: Throwable) {
        GroceryApp()
    }
}

/**
 * Process-wide [GroceryApp] shared by the Compose UI and the Android
 * AppFunctions service, so both read and mutate the same Loro replica.
 */
object GroceryAppSession {
    val app: GroceryApp by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        openPersistedGroceryApp()
    }
}
