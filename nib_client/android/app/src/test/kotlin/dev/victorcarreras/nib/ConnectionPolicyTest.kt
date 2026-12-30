package dev.victorcarreras.nib

import org.junit.Assert.assertEquals
import org.junit.Test

class ConnectionPolicyTest {
    @Test
    fun `a computer that is not paired may not stream, whether or not a link is up`() {
        assertEquals(ConnectionPolicy.REFUSED, ConnectionPolicy.forStream(paired = false, linkIsUp = false))
        assertEquals(ConnectionPolicy.REFUSED, ConnectionPolicy.forStream(paired = false, linkIsUp = true))
    }

    @Test
    fun `a paired computer streams unless another one already is`() {
        assertEquals(ConnectionPolicy.ACCEPTED, ConnectionPolicy.forStream(paired = true, linkIsUp = false))
        assertEquals(ConnectionPolicy.BUSY, ConnectionPolicy.forStream(paired = true, linkIsUp = true))
    }

    @Test
    fun `being asked whether it is paired, or to forget it, is answered by whether it is`() {
        assertEquals(ConnectionPolicy.ACCEPTED, ConnectionPolicy.forProbe(true))
        assertEquals(ConnectionPolicy.REFUSED, ConnectionPolicy.forProbe(false))
        assertEquals(ConnectionPolicy.ACCEPTED, ConnectionPolicy.forForget(true))
        assertEquals(ConnectionPolicy.REFUSED, ConnectionPolicy.forForget(false))
    }

    @Test
    fun `the answers keep the numbers the host reads`() {
        assertEquals(0, ConnectionPolicy.REFUSED)
        assertEquals(1, ConnectionPolicy.ACCEPTED)
        assertEquals(2, ConnectionPolicy.BUSY)
    }
}
