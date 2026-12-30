package io.github.nulijiazaizhong.pictrelmesh

import org.junit.Assert.*
import org.junit.Test

class ViewerStateTest {
    @Test fun outputCancelsRecoveryDeadline() {
        val timer = FrameDeadline()
        timer.arm(100, 6000)
        assertTrue(timer.expired(6100))
        for (now in 6100L..20100L step 1000) {
            timer.output(now)
            assertFalse(timer.expired(now + 999))
        }
        assertTrue(timer.expired(26100))
        timer.clear()
        assertFalse(timer.expired(99999))
    }

    @Test fun localNetworkPromptIsLimitedToUnapprovedP2pRequestsOnAndroid17() {
        val node = ServerProfile("A", "a.example", "A".repeat(43) + "=")
        val state = ViewerState(profiles = Profiles(listOf(node), 0), input = "012345678")
        assertTrue(state.needsLocalNetworkPermission(37, granted = false))
        assertFalse(state.needsLocalNetworkPermission(36, granted = false))
        assertFalse(state.needsLocalNetworkPermission(37, granted = true))
        assertFalse(state.copy(input = "").needsLocalNetworkPermission(37, granted = false))
        val web = node.copy(preferP2p = false).normalized()!!
        assertFalse(state.copy(profiles = Profiles(listOf(web), 0)).needsLocalNetworkPermission(37, false))
    }

    @Test fun permissionResultCanOnlyContinueTheOriginalRequestOnce() {
        val node = ServerProfile("A", "a.example", "A".repeat(43) + "=")
        val state = ViewerState(profiles = Profiles(listOf(node), 0), input = "012345678")
        val pending = PendingWatch()
        pending.request(state)
        assertFalse(pending.consume(state.copy(input = "123456789")))
        assertFalse(pending.consume(state))
        pending.request(state)
        assertFalse(pending.consume(state.copy(link = Room(state.input, node.origin()))))
        pending.request(state)
        assertFalse(pending.consume(state.copy(profiles = Profiles(listOf(node.copy(preferP2p = false)), 0))))
        pending.request(state)
        assertFalse(pending.consume(state.copy(profiles = Profiles(listOf(node.copy(host = "b.example")), 0))))
        assertTrue(pending.request(state))
        pending.cancel()
        assertFalse(pending.consume(state))
        assertTrue(pending.request(state))
        assertFalse(pending.request(state.copy(input = "123456789")))
        assertTrue(pending.consume(state))
        assertFalse(pending.consume(state))
    }

    @Test fun switchingServersClearsSharedDigitsButPreservesBoundLinks() {
        val a = ServerProfile("A", "a.example", "A".repeat(43) + "=")
        val b = a.copy(name = "B", host = "b.example")
        val room = Room("123456789", null)
        val initial = ViewerState(profiles = Profiles(listOf(a, b), 0), input = room.id, link = room)
        val next = initial.profiles.copy(selected = 1)
        assertEquals("", initial.withProfiles(next, true).input)
        assertNull(initial.withProfiles(next, true).link)
        val bound = initial.copy(link = room.copy(origin = b.origin()))
        assertTrue(bound.withProfiles(next, true).canJoin)
    }

    @Test fun otherOriginCannotReceiveIdEvenAfterConfirmation() {
        val server = ServerProfile("A", "test.example", "A".repeat(43) + "=")
        val link = Room("012345678", "https://other.example")
        val state = ViewerState(profiles = Profiles(listOf(server), 0), input = link.id, link = link)
        assertFalse(state.copy(confirmed = server).canJoin)
        assertTrue(state.copy(link = null).canJoin)
        assertFalse(state.copy(link = null, phase = Phase.Waiting).canJoin)
        val duplicate = state.copy(profiles = Profiles(listOf(server, server.copy(name = "B")), 0),
            link = link.copy(origin = server.origin()))
        assertFalse(duplicate.canJoin)
        assertTrue(duplicate.copy(confirmed = server).canJoin)
    }
}
