package vn.deskdive.phone

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import java.util.zip.Deflater
import java.util.zip.DeflaterOutputStream
import java.util.zip.Inflater
import java.util.zip.InflaterInputStream
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Same format as src/phone.rs on the computer. */
class Key(private val raw: ByteArray) {
    init { require(raw.size == 32) }

    private val parts = HashMap<String, MutableMap<Int, ByteArray>>()
    val pending get() = parts.isNotEmpty()

    fun topic(way: String): String {
        val h = MessageDigest.getInstance("SHA-256")
        h.update("deskdive-topic-$way".toByteArray())
        return h.digest(raw).take(16).joinToString("") { "%02x".format(it) }
    }

    fun seal(way: String, text: String): List<String> {
        val z = ByteArrayOutputStream()
        DeflaterOutputStream(z, Deflater(9, true)).use { it.write(text.toByteArray()) }
        val chunks = z.toByteArray().toList().chunked(PART)
        require(chunks.size <= 20) { "Tin quá dài" }
        val id = random(8)
        return chunks.mapIndexed { i, part ->
            val nonce = random(12)
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.ENCRYPT_MODE, SecretKeySpec(raw, "AES"), GCMParameterSpec(128, nonce))
            c.updateAAD(way.toByteArray())
            val plain = id + byteArrayOf(i.toByte(), chunks.size.toByte()) + part.toByteArray()
            B64.encodeToString(nonce + c.doFinal(plain))
        }
    }

    /** One relay message: a piece of what the computer sent. `id` is the same when the computer had to post it twice. */
    class Part(val id: String, val index: Int, val count: Int, val data: ByteArray)

    /** Throws if it was not made with this key. */
    fun part(way: String, body: String): Part {
        val data = Base64.getUrlDecoder().decode(body.trim())
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, SecretKeySpec(raw, "AES"), GCMParameterSpec(128, data, 0, 12))
        c.updateAAD(way.toByteArray())
        val plain = c.doFinal(data, 12, data.size - 12)
        require(plain[8] in 0 until plain[9])
        return Part(B64.encodeToString(plain.copyOf(8)), plain[8].toInt(), plain[9].toInt(), plain.copyOfRange(10, plain.size))
    }

    /** All pieces in order, back to text. */
    fun join(pieces: Collection<ByteArray>): String {
        val z = ByteArrayOutputStream()
        pieces.forEach(z::write)
        return InflaterInputStream(ByteArrayInputStream(z.toByteArray()), Inflater(true)).readBytes().decodeToString()
    }

    /** Null until the last part of a message arrives. Throws if it was not made with this key. */
    fun open(way: String, body: String): String? {
        val p = part(way, body)
        if (parts.size > 50) parts.clear()
        val got = parts.getOrPut(p.id) { sortedMapOf() }
        got[p.index] = p.data
        if (got.size < p.count) return null
        parts.remove(p.id)
        return join(got.values)
    }

    companion object {
        private const val PART = 2700
        const val TO_PHONE = "down"
        const val TO_PC = "up"
        private val B64 = Base64.getUrlEncoder().withoutPadding()
        private fun random(n: Int) = ByteArray(n).also { SecureRandom().nextBytes(it) }
        fun parse(s: String) = Key(Base64.getUrlDecoder().decode(s))
    }
}
