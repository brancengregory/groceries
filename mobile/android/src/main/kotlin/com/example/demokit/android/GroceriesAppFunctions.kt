package com.example.demokit.android

import androidx.annotation.RequiresApi
import androidx.appfunctions.AppFunctionDeclaration
import androidx.appfunctions.AppFunctionElementNotFoundException
import androidx.appfunctions.AppFunctionInvalidArgumentException
import androidx.appfunctions.AppFunctionSerializable
import androidx.appfunctions.AppFunctionService
import androidx.appfunctions.AppFunctionServiceEntryPoint
import com.example.demokit.GroceryApp
import com.example.demokit.GroceryException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import ui.GroceryAppSession
import ui.configureGroceriesStorage
import ui.saveSnapshot

/** One grocery item as exposed to Android AI agents. */
@AppFunctionSerializable(isDescribedByKDoc = true)
data class GroceryItemStatus(
    /** The display name of the grocery item. */
    val name: String,
    /** Whether the item has been checked off as bought. */
    val checked: Boolean,
)

/** The shared groceries list and the names added by the current request. */
@AppFunctionSerializable(isDescribedByKDoc = true)
data class GroceryListResult(
    /** All current items on the shared groceries list, in display order. */
    val items: List<GroceryItemStatus>,
    /** Names of items added during this call; empty for read-only or check-off calls. */
    val addedItems: List<String>,
)

/**
 * Exposes the shared groceries list to Android's intelligence system as
 * AppFunctions (Android's on-device MCP-style tool registry).
 */
@RequiresApi(36)
@AppFunctionServiceEntryPoint(
    serviceName = "GroceriesAppFunctionService",
    appFunctionXmlFileName = "groceries_app_functions",
)
abstract class BaseGroceriesAppFunctionService : AppFunctionService() {
    /**
     * Adds one or more named items to the shared groceries shopping list.
     *
     * @param items The names of the grocery items to add, for example ["milk", "eggs"].
     * @return The updated shared grocery list and the names that were added.
     */
    @AppFunctionDeclaration(isDescribedByKDoc = true)
    suspend fun addGroceryItems(items: List<String>): GroceryListResult =
        withContext(Dispatchers.IO) {
            val app = openSharedApp()
            val names = items.map { it.trim() }.filter { it.isNotEmpty() }
            if (names.isEmpty()) {
                throw AppFunctionInvalidArgumentException(
                    "At least one non-empty grocery item name is required.",
                )
            }
            val added = mutableListOf<String>()
            try {
                for (name in names) {
                    app.addItem(name)
                    added.add(name)
                }
            } catch (error: Throwable) {
                throw asAppFunctionException(error)
            }
            persist(app)
            buildResult(app, added)
        }

    /**
     * Lists the current items on the shared groceries list and whether each is checked off.
     *
     * @return All current grocery items in display order with their checked state.
     */
    @AppFunctionDeclaration(isDescribedByKDoc = true)
    suspend fun listGroceries(): GroceryListResult =
        withContext(Dispatchers.IO) {
            val app = openSharedApp()
            try {
                buildResult(app, emptyList())
            } catch (error: Throwable) {
                throw asAppFunctionException(error)
            }
        }

    /**
     * Marks an existing item on the shared groceries list as checked off by name.
     *
     * @param itemName The name of the grocery item to check off, matched case-insensitively.
     * @return The updated shared grocery list.
     */
    @AppFunctionDeclaration(isDescribedByKDoc = true)
    suspend fun checkOffGroceryItem(itemName: String): GroceryListResult =
        withContext(Dispatchers.IO) {
            val target = itemName.trim()
            if (target.isEmpty()) {
                throw AppFunctionInvalidArgumentException("Grocery item name must not be empty.")
            }
            val app = openSharedApp()
            try {
                val match =
                    app.listItems()
                        .sortedBy { it.order }
                        .firstOrNull { it.name.equals(target, ignoreCase = true) }
                        ?: throw AppFunctionElementNotFoundException(
                            "No grocery item named \"$target\" is on the list.",
                        )
                if (!match.checked) {
                    app.toggleChecked(match.id)
                }
                persist(app)
                buildResult(app, emptyList())
            } catch (error: GroceryException) {
                throw asAppFunctionException(error)
            } catch (error: Throwable) {
                if (error is androidx.appfunctions.AppFunctionException) throw error
                throw asAppFunctionException(error)
            }
        }

    private fun openSharedApp(): GroceryApp {
        configureGroceriesStorage(applicationContext.filesDir.absolutePath)
        return GroceryAppSession.app
    }

    private fun persist(app: GroceryApp) {
        runCatching { saveSnapshot(app.snapshotBytes()) }
    }

    private fun buildResult(
        app: GroceryApp,
        addedItems: List<String>,
    ): GroceryListResult {
        val items =
            app.listItems()
                .sortedBy { it.order }
                .map { GroceryItemStatus(name = it.name, checked = it.checked) }
        return GroceryListResult(items = items, addedItems = addedItems)
    }

    private fun asAppFunctionException(error: Throwable): AppFunctionInvalidArgumentException {
        val raw = error.message ?: "Groceries request failed."
        val cleaned =
            raw
                .removePrefix("reason=")
                .removePrefix("message=")
                .ifBlank { "Groceries request failed." }
        return AppFunctionInvalidArgumentException(cleaned)
    }
}
