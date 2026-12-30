package dev.victorcarreras.nib

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingWindowTest {
    @Test
    fun `a window that was never opened admits nobody`() {
        val window = PairingWindow()
        assertFalse(window.isOpen)
        assertFalse(window.use())
    }

    @Test
    fun `an open window admits one attempt and then closes`() {
        val window = PairingWindow()
        window.open()
        assertTrue(window.isOpen)
        assertTrue(window.use())
        assertFalse(window.isOpen)
        assertFalse(window.use())
    }

    @Test
    fun `closing says whether there was a window to close`() {
        val window = PairingWindow()
        assertFalse(window.close())
        window.open()
        assertTrue(window.close())
        assertFalse(window.use())
        assertFalse(window.close())
    }

    @Test
    fun `opening it again after an attempt gives another attempt`() {
        val window = PairingWindow()
        window.open()
        assertTrue(window.use())
        window.open()
        assertTrue(window.use())
    }
}
