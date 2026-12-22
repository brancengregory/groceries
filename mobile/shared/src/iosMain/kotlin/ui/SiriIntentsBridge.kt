package ui

/**
 * Swift-facing hooks for the in-app Siri/App Intents
 * (`mobile/ios/App/AddGroceryItemIntent.swift`).
 *
 * The intents run in the app's process, so they operate on the live
 * [GroceryAppSession] shared with the Compose UI instead of opening a second
 * Rust core from a snapshot file. `GroceryViewModel`'s `StoreListener` already
 * persists the mutated list and refreshes the visible UI, so these helpers only
 * mutate and describe the session.
 */

// Siri reads the dialog aloud; keep the spoken summary short for long lists.
private const val SUMMARY_ITEM_LIMIT = 6

/** Adds an item to the live list; returns a user-facing error or null on success. */
fun siriAddItem(name: String): String? {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) {
        return "Item name is empty"
    }
    return runCatching { GroceryAppSession.app.addItem(trimmed) }
        .exceptionOrNull()
        ?.let(::describeGroceryError)
}

/**
 * Checks off the first item matching [name] (case-insensitive) on the live
 * list; returns a user-facing error or null on success. An already checked
 * item is left checked, matching the "check off" wording of the Siri phrase.
 */
fun siriCheckOffItem(name: String): String? {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) {
        return "Item name is empty"
    }
    return runCatching {
        val app = GroceryAppSession.app
        val match =
            app.listItems()
                .sortedBy { it.order }
                .firstOrNull { it.name.equals(trimmed, ignoreCase = true) }
        when {
            match == null -> "No item named \"$trimmed\" is on the list"
            match.checked -> null
            else -> {
                app.toggleChecked(match.id)
                null
            }
        }
    }.getOrElse(::describeGroceryError)
}

/**
 * Short spoken summary of the live list with each item's checked state, e.g.
 * `2 items on the list: milk (checked), eggs`.
 */
fun siriListSummary(): String {
    val items =
        runCatching { GroceryAppSession.app.listItems() }
            .getOrNull()
            .orEmpty()
            .sortedBy { it.order }
    if (items.isEmpty()) {
        return "The list is empty"
    }
    val shown =
        items
            .take(SUMMARY_ITEM_LIMIT)
            .joinToString(", ") { item -> if (item.checked) "${item.name} (checked)" else item.name }
    val countLabel = if (items.size == 1) "1 item on the list" else "${items.size} items on the list"
    val hidden = items.size - SUMMARY_ITEM_LIMIT
    return if (hidden > 0) "$countLabel: $shown, and $hidden more" else "$countLabel: $shown"
}
