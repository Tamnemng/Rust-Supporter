package vn.deskdive.phone

import org.junit.Assert.*
import org.junit.Test
import java.io.File

class KeyTest {
    private val key = Key(ByteArray(32) { 7 })
    private val dir = File("src/test/resources")

    @Test fun readsWhatRustWrote() {
        val (up, down, sealed) = File(dir, "rust.txt").readLines()
        assertEquals(up, key.topic(Key.TO_PC))
        assertEquals(down, key.topic(Key.TO_PHONE))
        assertTrue(key.open(Key.TO_PHONE, sealed)!!.contains("Xin chào 🐛"))
    }

    @Test fun splitsAndRejoins() {
        val r = java.util.Random(1)
        val text = (1..9000).map { 'a' + r.nextInt(26) }.joinToString("")
        val parts = key.seal(Key.TO_PC, text)
        assertTrue(parts.size > 1 && parts.all { it.length <= 4096 })
        assertEquals(text, parts.reversed().map { key.open(Key.TO_PC, it) }.last())
        assertFalse(key.pending)
        assertTrue(runCatching { key.open(Key.TO_PHONE, parts[0]) }.isFailure)
    }

    @Test fun piecesCarryTheirPlace() {
        val r = java.util.Random(2)
        val text = (1..9000).map { 'a' + r.nextInt(26) }.joinToString("")
        val got = key.seal(Key.TO_PHONE, text).map { key.part(Key.TO_PHONE, it) }
        assertEquals(1, got.map { it.id }.toSet().size)
        assertEquals(got.indices.toList(), got.map { it.index })
        assertTrue(got.all { it.count == got.size })
        assertEquals(text, key.join(got.map { it.data }))
    }

    /** Leaves a sample for the Rust test "android_interop". */
    @Test fun writesSampleForRust() =
        File(dir, "android.txt").writeText(key.seal(Key.TO_PC, """{"text":"Xin chào từ điện thoại 📱"}""")[0])
}
