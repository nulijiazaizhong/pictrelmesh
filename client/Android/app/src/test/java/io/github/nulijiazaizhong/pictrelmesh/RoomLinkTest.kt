package io.github.nulijiazaizhong.pictrelmesh

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RoomLinkTest {
    private val server = ServerProfile("主节点", "Watch.Example:21116", "A".repeat(43) + "=", null)

    @Test
    fun parsesIdOrExactHttpsRoom() {
        assertEquals(Room("012345678", null), parseRoom("012 345 678"))
        assertEquals(Room("012345678", null), parseRoom("012345678"))
        assertEquals(
            Room("123456789", "https://watch.example:8443"),
            parseRoom("https://watch.example:8443/room/123456789/?from=share")
        )
        assertEquals(
            Room("012345678", "https://watch.example"),
            parseRoom(" HTTPS://WATCH.EXAMPLE:443/room/012345678?x=1#fragment ")
        )
    }

    @Test
    fun rejectsMalformedAndAmbiguousInput() {
        for (input in listOf(
            "", "12345678", "1234567890", "１２３４５６７８９", "123-456-789", "123\t456789",
            "http://watch.example/room/123456789", "https://user@watch.example/room/123456789",
            "https://@watch.example/room/123456789", "https://watch.example/room/1234567890",
            "https://watch.example/room/123456789/more", "https://watch.example/room/%3123456789",
            "https://watch.example:0/room/123456789", "https://watch.example:65536/room/123456789",
            "https://watch.example:/room/123456789", "https://watch.example/room/123 456 789",
            "https://watch.example/a/../room/123456789", "https://bad_host/room/123456789"
        )) assertNull(input, parseRoom(input))
    }

    @Test
    fun wrongOriginRequiresSelection() {
        val room = parseRoom("https://watch.example/room/123456789")!!
        val other = server.copy(name = "备用", webOrigin = "https://other.example")
        val alternate = other.copy(webOrigin = "https://watch.example:443/")
        assertTrue(room.requiresSelection(Profiles()))
        assertTrue(room.requiresSelection(Profiles(listOf(other), 0)))
        assertTrue(room.requiresSelection(Profiles(listOf(server.copy(webOrigin = "http://watch.example")), 0)))
        assertTrue(room.requiresSelection(Profiles(listOf(server, other), 1)))
        assertTrue(room.requiresSelection(Profiles(listOf(server, alternate), 0)))
        assertTrue(room.requiresSelection(Profiles(listOf(server.copy(webOrigin = "watch.example:8443")), 0)))
        assertFalse(room.requiresSelection(Profiles(listOf(server, other), 0)))
        assertFalse(Room("123456789", null).requiresSelection(Profiles(listOf(server, alternate), 1)))
        assertTrue(Room("123456789", null).requiresSelection(Profiles()))
    }

    @Test
    fun switchingTargetClearsOldRoom() {
        val profiles = Profiles(listOf(server, server.copy(name = "备用", host = "other.example")), 0)
        val room = Room("012345678", null)
        assertNull(profiles.retainedRoom(profiles.copy(selected = 1), room))
        assertNull(profiles.retainedRoom(Profiles(), room))
        assertNull(profiles.retainedRoom(Profiles(listOf(server.copy(webOrigin = "other.example")), 0), room))
        assertEquals(room, profiles.retainedRoom(Profiles(listOf(server), 0), room))
    }

    @Test fun onlyP2pProfilesUseTheNodeEndpointAndKey() {
        val node = server.copy(host = " node.example:1234 ", webOrigin = "Web.example:8443/").normalized()!!
        assertTrue(node.preferP2p)
        assertEquals("node.example:1234", node.nodeHost)
        assertEquals(server.key, node.nodeKey)
        val web = node.copy(preferP2p = false).normalized()!!
        assertFalse(web.preferP2p)
        assertEquals("https://web.example:8443", web.origin())
        assertEquals("", web.nodeHost)
        assertEquals("", web.nodeKey)
        assertNull(Profiles(listOf(node), 0).retainedRoom(Profiles(listOf(web), 0), Room("012345678", null)))
    }

    @Test
    fun validatesNodeAndNormalizesWebAddressSeparately() {
        assertEquals("https://watch.example", server.origin())
        assertEquals(21116, server.copy(host = "127.0.0.1").port)
        assertEquals(65534, server.copy(host = "127.0.0.1:65534").port)
        assertEquals("https://127.0.0.1", server.copy(host = "127.0.0.1:1", webOrigin = " ").origin())
        assertEquals("https://web.example:8443", server.copy(webOrigin = "Web.Example:8443/").origin())
        for (host in listOf("", "https://watch.example", "a:", "a:0", "a:+1", "a:65535", "a:1:2",
            "foo_bar", "1.2.3.256", "-bad.example", "a..b", "a/b", "a@b")) {
            assertNull(host, server.copy(host = host).normalized())
        }
        for (web in listOf("http://localhost", "https://foo@bar", "foo/path", "foo?", "foo#", "foo:0")) {
            assertNull(web, server.copy(webOrigin = web).normalized())
        }
    }
}
