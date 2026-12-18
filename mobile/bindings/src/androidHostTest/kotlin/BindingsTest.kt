import com.example.demokit.GroceryApp
import com.example.demokit.GroceryException
import com.example.demokit.GroceryItemRecord
import com.example.demokit.SharedListProfile
import com.example.demokit.StoreListener
import com.example.demokit.createInviteCode
import com.example.demokit.parseInviteCode
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BindingsTest {
    @Test
    fun add_list_toggle_move_remove_round_trip() {
        val app = GroceryApp()
        try {
            app.addItem("Milk")
            app.addItem("Eggs")
            app.addItem("Bread")

            val initial = app.listItems()
            assertEquals(listOf("Milk", "Eggs", "Bread"), initial.map { it.name })
            assertEquals(listOf(0u, 1u, 2u), initial.map { it.order })
            assertTrue(initial.none { it.checked })

            val eggs = initial.first { it.name == "Eggs" }
            app.toggleChecked(eggs.id)
            assertTrue(app.listItems().first { it.id == eggs.id }.checked)

            val bread = initial.first { it.name == "Bread" }
            app.moveItem(bread.id, 0u)
            val moved = app.listItems()
            assertEquals(listOf("Bread", "Milk", "Eggs"), moved.map { it.name })
            assertEquals(listOf(0u, 1u, 2u), moved.map { it.order })
            assertTrue(moved.first { it.name == "Eggs" }.checked)

            app.removeItem(bread.id)
            val remaining = app.listItems()
            assertEquals(listOf("Milk", "Eggs"), remaining.map { it.name })
            assertEquals(listOf(0u, 1u), remaining.map { it.order })
        } finally {
            app.close()
        }
    }

    @Test
    fun listener_receives_initial_snapshot_and_local_updates() {
        val app = GroceryApp()
        try {
            app.addItem("Milk")
            val snapshots = mutableListOf<List<GroceryItemRecord>>()
            val listener =
                object : StoreListener {
                    override fun onItemsChanged(items: List<GroceryItemRecord>) {
                        snapshots.add(items)
                    }
                }

            app.setListener(listener)
            assertEquals(1, snapshots.size)
            assertEquals(listOf("Milk"), snapshots.last().map { it.name })

            app.addItem("Eggs")
            assertTrue(snapshots.size >= 2)
            assertEquals(listOf("Milk", "Eggs"), snapshots.last().map { it.name })

            val eggs = snapshots.last().first { it.name == "Eggs" }
            app.toggleChecked(eggs.id)
            assertTrue(snapshots.last().first { it.id == eggs.id }.checked)

            app.clearListener()
            val countAfterClear = snapshots.size
            app.addItem("Bread")
            assertEquals(countAfterClear, snapshots.size)
        } finally {
            app.close()
        }
    }

    @Test
    fun invalid_commands_surface_domain_errors() {
        val app = GroceryApp()
        try {
            val emptyName = runCatching { app.addItem("   ") }.exceptionOrNull()
            assertTrue(emptyName is GroceryException.Domain)
            assertTrue(emptyName.message.orEmpty().contains("empty"))

            val invalidToggle = runCatching { app.toggleChecked("missing-id") }.exceptionOrNull()
            assertTrue(invalidToggle is GroceryException.Domain)

            val invalidMove = runCatching { app.moveItem("missing-id", 0u) }.exceptionOrNull()
            assertTrue(invalidMove is GroceryException.Domain)

            val invalidRemove = runCatching { app.removeItem("missing-id") }.exceptionOrNull()
            assertTrue(invalidRemove is GroceryException.Domain)

            app.addItem("Milk")
            val milk = app.listItems().single()
            val outOfBounds = runCatching { app.moveItem(milk.id, 5u) }.exceptionOrNull()
            assertTrue(outOfBounds is GroceryException.Domain)
        } finally {
            app.close()
        }
    }

    @Test
    fun invalid_ticket_surfaces_invalid_ticket_error() {
        val app = GroceryApp()
        try {
            val failure = runCatching { app.joinSession("not-a-groceries-ticket") }.exceptionOrNull()
            assertNotNull(failure)
            assertTrue(failure is GroceryException.InvalidTicket)
        } finally {
            app.close()
        }
    }

    @Test
    fun invite_code_round_trip() {
        val profile =
            SharedListProfile(
                listId = "11111111-1111-1111-1111-111111111111",
                secret = "22222222-2222-2222-2222-222222222222",
                anchorTicket = "groceries-ticket-v1:test-ticket",
            )
        val code = createInviteCode(profile)
        assertTrue(code.startsWith("groceries-invite-v1:"))
        assertEquals(profile, parseInviteCode(code))
    }

    @Test
    fun malformed_invite_surfaces_invalid_invite_error() {
        val failure = runCatching { parseInviteCode("not-a-groceries-invite") }.exceptionOrNull()
        assertNotNull(failure)
        assertTrue(failure is GroceryException.InvalidInvite)
    }
}
