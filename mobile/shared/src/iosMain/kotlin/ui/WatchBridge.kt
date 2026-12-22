package ui

/**
 * Swift-facing hooks for the iOS WatchConnectivity bridge (`App/WatchBridge.swift`).
 *
 * watchOS blocks low-level networking for ordinary apps (TN3135), so the watch
 * cannot join the iroh swarm itself. The phone owns the shared replica in
 * [GroceryAppSession] and mirrors it to the watch over WCSession: these
 * functions produce the JSON payload the watch renders and apply the add /
 * check-off commands the watch sends back.
 */

/** JSON payload for the watch: `{"items":[{"id":…,"name":…,"checked":…,"order":…}]}`. */
fun watchItemsJson(): String {
    val items =
        runCatching { GroceryAppSession.app.listItems() }
            .getOrNull()
            .orEmpty()
            .sortedBy { it.order }
    return buildString {
        append("{\"items\":[")
        items.forEachIndexed { index, item ->
            if (index > 0) {
                append(',')
            }
            append("{\"id\":")
            appendJsonString(item.id)
            append(",\"name\":")
            appendJsonString(item.name)
            append(",\"checked\":")
            append(if (item.checked) "true" else "false")
            append(",\"order\":")
            append(item.order.toString())
            append('}')
        }
        append("]}")
    }
}

/** Applies an add command from the watch; returns an error message or null on success. */
fun watchAddItem(name: String): String? {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) {
        return "Item name is empty"
    }
    return runCatching { GroceryAppSession.app.addItem(trimmed) }
        .exceptionOrNull()
        ?.let(::describeGroceryError)
}

/** Applies a check-off command from the watch; returns an error message or null on success. */
fun watchToggleChecked(id: String): String? =
    runCatching { GroceryAppSession.app.toggleChecked(id) }
        .exceptionOrNull()
        ?.let(::describeGroceryError)

/** Unwraps the short reason the Rust core carries for dialogs (watch and Siri). */
internal fun describeGroceryError(error: Throwable): String {
    val raw = error.message?.takeIf { it.isNotBlank() } ?: "Could not update the list"
    return raw.removePrefix("message=").removePrefix("reason=")
}

private fun StringBuilder.appendJsonString(value: String) {
    append('"')
    for (ch in value) {
        when (ch) {
            '"' -> append("\\\"")
            '\\' -> append("\\\\")
            '\n' -> append("\\n")
            '\r' -> append("\\r")
            '\t' -> append("\\t")
            else -> append(if (ch < ' ') ' ' else ch)
        }
    }
    append('"')
}
