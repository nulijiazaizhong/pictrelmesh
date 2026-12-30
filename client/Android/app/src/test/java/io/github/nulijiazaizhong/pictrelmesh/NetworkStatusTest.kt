package io.github.nulijiazaizhong.pictrelmesh

import org.junit.Assert.*
import org.junit.Test

class NetworkStatusTest {
    private val home = ServerProfile("原节点", "a.example", "A".repeat(43) + "=")
    private val other = home.copy(name = "备用", host = "b.example")
    private val profiles = Profiles(listOf(
        home.copy(name = "相同节点", host = "A.EXAMPLE:21116", key = home.key.trimEnd('=')),
        home.copy(name = "旧配置", host = "web.example", preferP2p = false), home, other,
        other.copy(name = "另一公钥", key = "B" + "A".repeat(42) + "="),
        other.copy(name = "另一个端口", host = "b.example:21117"),
        other.copy(name = "副本", host = "B.example:21116")
    ), 2)
    private val watching = ViewerState(profiles = profiles, phase = Phase.Viewing,
        stats = StreamStats(route = StreamRoute.Direct), network = NetworkStatus.parse("3 0 1 -1 -1 0"))

    @Test fun parsesPendingFailureAndMalformedSnapshots() {
        val trial = NetworkStatus.parse("3 1 1 -1 3 2147483647")
        assertEquals(3, trial.pending)
        assertEquals(2147483647L, trial.trial)
        assertEquals("新节点试播失败 已恢复原线路", NetworkStatus.parse("3 1 1 -1 -1 0 新节点试播失败 已恢复原线路").error)
        for (text in listOf("", "3 1 1 -1 -1", "4 0 1 -1 -1 0", "3 3 1 -1 -1 0", "1 1 2 0 0 0",
            "1 1 1 -2 1 0", "3 0 1 -1 -1 -1", "3 0 1 -1 -1 1")) {
            assertEquals(NetworkStatus(), NetworkStatus.parse(text))
        }
    }

    @Test fun rejectedRequestStaysVisibleUntilTheNextChoiceOrNetworkChange() {
        val status = watching.network
        val rejected = status.updated(status, accepted = false)
        assertTrue(rejected.error.isNotBlank())
        assertEquals(rejected.error, rejected.updated(status).error)
        assertTrue(rejected.updated(status, accepted = true).error.isEmpty())
        assertTrue(rejected.updated(status.copy(mask = 1)).error.isEmpty())
        assertEquals("分享端拒绝", rejected.updated(status.copy(error = "分享端拒绝")).error)
        assertTrue(status.updated(status.copy(pending = 3), accepted = false).error.isEmpty())
    }

    @Test fun relayCanSwitchBackToDirectOrAutoAndKeepNewRelay() {
        val relay = watching.copy(stats = StreamStats(route = StreamRoute.Relay),
            network = NetworkStatus.parse("3 2 1 3 -1 0"))
        assertTrue(relay.canRoute(1))
        assertTrue(relay.canRoute(0))
        assertFalse(relay.canRoute(2))
        assertEquals("备用", relay.actualNode?.name)
        val direct = watching.copy(network = NetworkStatus.parse("3 0 1 3 -1 0"))
        assertEquals("原节点", direct.actualNode?.name)
        assertEquals(3, direct.relayIndex)
        assertTrue(direct.canRoute(2))
        assertFalse(direct.canRoute(3))
        assertFalse(direct.copy(network = NetworkStatus.parse("1 0 1 -1 -1 0")).canRoute(2))
        assertFalse(relay.copy(network = NetworkStatus.parse("2 2 1 -1 -1 0")).canRoute(1))
    }

    @Test fun switchTargetsKeepOriginalIndicesAndPreferTheSelectedAlias() {
        assertEquals(2, watching.relayIndex)
        assertEquals(listOf(3, 4, 5), watching.nodeTargets)
        val switched = watching.copy(network = NetworkStatus.parse("3 2 1 3 -1 0"))
        assertEquals(listOf(2, 4, 5), switched.nodeTargets)
        assertEquals(2, switched.profiles.selected)
        val back = watching.copy(network = NetworkStatus.parse("3 2 1 2 -1 0"))
        assertEquals(listOf(3, 4, 5), back.nodeTargets)
        val unsupported = watching.copy(network = NetworkStatus.parse("3 0 0 -1 -1 0"))
        assertTrue(unsupported.nodeTargets.isEmpty())
        assertTrue(unsupported.canRoute(2))
    }

    @Test fun lostRelayCanReconnectEvenWhenItIsTheOnlyNode() {
        val lost = watching.copy(network = NetworkStatus.parse("1 0 1 -1 -1 0"))
        assertEquals(listOf(0), lost.copy(profiles = Profiles(listOf(home), 0)).nodeTargets)
        assertEquals(-1, lost.relayIndex)
        assertEquals(listOf(2, 3, 4, 5), lost.nodeTargets)
        val lostOther = lost.copy(network = NetworkStatus.parse("1 0 1 3 -1 0"))
        assertEquals(-1, lostOther.relayIndex)
        assertEquals(listOf(2, 3, 4, 5), lostOther.nodeTargets)
        assertFalse(lostOther.canRoute(2))
    }

    @Test fun registrationKeepsTheOriginalNodeUntilTrialFramesBegin() {
        val registering = watching.copy(stats = StreamStats(route = StreamRoute.Relay),
            network = NetworkStatus.parse("3 2 1 -1 3 0"))
        assertEquals("原节点", registering.actualNode?.name)
        val trial = registering.copy(phase = Phase.Receiving, network = NetworkStatus.parse("3 2 1 -1 3 7"))
        assertEquals("备用", trial.actualNode?.name)
        assertEquals(2, trial.relayIndex)
        assertEquals("原节点", trial.copy(network = NetworkStatus.parse("3 2 1 -1 -1 0 试播失败")).actualNode?.name)
    }

    @Test fun pauseWebAndPendingDisableChangesButFailureReenablesThem() {
        for (locked in listOf(watching.copy(phase = Phase.Blank), watching.copy(phase = Phase.Recovering),
            watching.copy(stats = StreamStats(route = StreamRoute.Web)), watching.copy(network = NetworkStatus()),
            watching.copy(network = NetworkStatus.parse("3 0 1 -1 3 0")),
            watching.copy(network = NetworkStatus.parse("3 0 1 -1 3 9")))) {
            assertFalse(locked.canRoute(2))
            assertTrue(locked.nodeTargets.isEmpty())
        }
        val failed = watching.copy(network = NetworkStatus.parse("3 0 1 -1 -1 0 分享端未配置相同节点"))
        assertEquals("原节点", failed.actualNode?.name)
        assertTrue(failed.canRoute(2))
        assertTrue(3 in failed.nodeTargets)
    }
}
