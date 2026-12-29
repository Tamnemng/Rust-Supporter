package vn.deskdive.phone

import android.app.Application
import android.content.Context
import android.os.PowerManager
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.Base64
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** Speaks like src/home.rs: one answer for each question, held until there is news. */
class FakeHome(private val key: Key) : AutoCloseable {
    private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val url = "http://127.0.0.1:${server.localPort}"
    private val rows = ArrayList<String>()
    val asked = CopyOnWriteArrayList<String>()
    val got = CopyOnWriteArrayList<JSONObject>()
    private val socks = CopyOnWriteArrayList<Socket>()
    /** What Cloudflare says when the computer is off. */
    @Volatile var down = false
    @Volatile var hold = 2000L
    private val lock = Object()

    init { thread(isDaemon = true) { while (!server.isClosed) runCatching { server.accept().let { s -> socks += s; thread(isDaemon = true) { runCatching { while (serve(s)) Unit } } } } } }

    private fun serve(s: Socket): Boolean {
        val i = s.getInputStream()
        fun line() = buildString { while (true) { val c = i.read(); if (c < 0) error("closed"); if (c == 10) break; if (c != 13) append(c.toChar()) } }
        val first = line()
        val size = generateSequence { line() }.takeWhile { it.isNotEmpty() }.toList().firstOrNull { it.startsWith("Content-Length:", true) }?.substringAfter(':')?.trim()?.toInt() ?: 0
        val body = String(ByteArray(size).also { var n = 0; while (n < size) n += i.read(it, n, size - n) })
        val path = first.split(' ')[1]
        fun say(code: Int, text: String) = s.getOutputStream().run { write("HTTP/1.1 $code X\r\nContent-Length: ${text.length}\r\n\r\n$text".toByteArray()); flush(); true }
        if (down) return say(530, "error 1033")
        if (!path.startsWith("/${key.topic("home")}/")) return say(404, "")
        if (first.startsWith("POST")) { got += JSONObject(key.open(Key.TO_PC, body)!!); return say(200, "{}") }
        if (path.endsWith("/ok")) return say(200, "ok")
        asked += path
        val since = path.substringAfter("since=").substringBefore('&').toInt()
        val end = System.currentTimeMillis() + if ("wait=0" in path) 0 else hold
        val out = synchronized(lock) {
            while (rows.size <= since && System.currentTimeMillis() < end) lock.wait(maxOf(1, end - System.currentTimeMillis()))
            rows.drop(since).mapIndexed { n, b -> JSONObject().put("event", "message").put("id", "${since + n + 1}").put("time", System.currentTimeMillis() / 1000).put("message", b) }
        }
        return say(200, (listOf(JSONObject().put("event", "open").put("time", System.currentTimeMillis() / 1000)) + out).joinToString("") { "$it\n" })
    }

    fun post(body: String) = synchronized(lock) { rows += body; lock.notifyAll() }
    fun cut() { socks.forEach { it.close() }; socks.clear() }
    override fun close() { server.close(); cut() }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class HomeTest {
    private val app: Application get() = RuntimeEnvironment.getApplication()
    private val raw = ByteArray(32) { 9 }
    private val key = Key(raw)
    private val relay = FakeRelay()
    private val home = FakeHome(key)
    private lateinit var store: Store
    private var link: Link? = null
    private fun one(s: Store?) = Store::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, s)
    private fun J(vararg p: Pair<String, Any>) = JSONObject().apply { p.forEach { put(it.first, it.second) } }

    @Before fun pair() {
        app.getSharedPreferences("link", 0).edit().clear().putString("key", Base64.getUrlEncoder().withoutPadding().encodeToString(raw))
            .putString("relay", relay.url).putString("home", home.url).putBoolean("synced", true).commit()
        MainActivity.showing = null
        store = Store::class.java.getDeclaredConstructor(Context::class.java).apply { isAccessible = true }.newInstance(app)
        one(store)
        Notifier(app).channels()
    }

    @After fun end() { link?.stop(); relay.close(); home.close(); one(null) }

    private fun start() {
        val lock = app.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "t").apply { setReferenceCounted(false) }
        link = Link(store, lock, { Notifier(app).flush() }, {}).also { it.restart() }
    }
    private fun until(what: String, ms: Long = 8000, f: () -> Boolean) {
        val end = System.nanoTime() + ms * 1_000_000
        while (!f()) { assertTrue("no $what", System.nanoTime() < end); Thread.sleep(10) }
    }
    private fun seal(text: String) = key.seal(Key.TO_PHONE, J("type" to "text", "text" to text).toString())
    private fun said() = store.messages("assistant").map { it.text }

    @Test fun messagesComeStraightFromTheComputerAndGoStraightBack() {
        seal("trước").forEach(home::post)
        start()
        until("first") { said() == listOf("trước") }
        until("near") { store.near && store.online }
        for (i in 1..30) { seal("tin $i").forEach(home::post); if (i % 7 == 0) Thread.sleep(30) }
        until("all") { said().size == 31 }
        assertEquals(listOf("trước") + (1..30).map { "tin $it" }, said())
        assertEquals(31L, store.homeLast)
        store.send(J("type" to "text", "text" to "làm đi"))
        assertEquals("làm đi", home.got.single().getString("text"))
        assertTrue(relay.posts.isEmpty() && relay.asked.isEmpty())
    }

    @Test fun aLongMessageInPiecesArrivesWhole() {
        val long = (1..4000).joinToString(" ") { (it * 7919 % 100003).toString(36) }
        seal(long).also { assertTrue(it.size > 1) }.forEach(home::post)
        start()
        until("long") { said() == listOf(long) }
        until("near") { store.near }
        store.send(J("type" to "text", "text" to "ngắn"))
        assertEquals(1, home.got.size)
    }

    @Test fun withTheComputerUnreachableTheRelayTakesOverAndNothingComesTwice() {
        start()
        until("near") { store.near }
        val a = seal("một")
        a.forEach(home::post)
        until("one") { said() == listOf("một") }
        home.down = true
        home.cut()
        until("relay") { relay.streams.isNotEmpty() && !store.near && store.online }
        a.forEach(relay::post) // the computer copied it there as well
        val b = seal("hai")
        b.forEach(relay::post)
        until("two") { "hai" in said() }
        store.send(J("type" to "text", "text" to "qua ntfy"))
        assertEquals(1, relay.posts.size)
        // Back again: the same one waits there too.
        home.down = false
        b.forEach(home::post)
        seal("ba").forEach(home::post)
        link!!.restart()
        until("three") { "ba" in said() }
        assertEquals(listOf("một", "hai", "ba"), said())
    }

    @Test fun backFromTheRelayTheStateIsAskedForAgainAndLateStepsStayAway() {
        start()
        until("near") { store.near }
        home.down = true
        home.cut()
        until("relay") { relay.streams.isNotEmpty() && !store.near && store.online }
        seal("xong").forEach(relay::post)
        until("answer") { said() == listOf("xong") }
        val before = home.got.size
        key.seal(Key.TO_PHONE, J("type" to "events", "sid" to "s", "task" to 0, "items" to org.json.JSONArray().put(J("how" to "tool", "text" to "bước cũ"))).toString()).forEach(home::post)
        home.down = false
        link!!.restart()
        until("sync") { home.got.drop(before).map { it.getString("type") }.containsAll(listOf("sync", "sessions")) }
        assertTrue(store.messages("session:s").isEmpty())
        assertFalse(store.strayed)
        // From now on steps are shown again.
        key.seal(Key.TO_PHONE, J("type" to "events", "sid" to "s", "task" to 0, "items" to org.json.JSONArray().put(J("how" to "tool", "text" to "bước mới"))).toString()).forEach(home::post)
        until("step") { store.messages("session:s").map { it.text } == listOf("bước mới") }
    }

    @Test fun aNewAddressIsFollowedAndAnOldOneIgnored() {
        app.getSharedPreferences("link", 0).edit().putString("home", "").commit()
        start()
        until("relay") { relay.streams.isNotEmpty() }
        val prefs = app.getSharedPreferences("link", 0)
        store.apply(J("type" to "home", "url" to "https://new.example/", "at" to 20))
        store.apply(J("type" to "home", "url" to "https://old.example", "at" to 10))
        store.apply(J("type" to "home", "url" to "http://plain.example", "at" to 30))
        assertEquals("https://new.example", store.home)
        prefs.edit().putString("home", home.url).commit()
        link!!.restart()
        until("near") { store.near }
    }

    @Test fun aSendThatFailsHalfwayTakesTheOtherRoad() {
        start()
        until("near") { store.near }
        home.down = true
        val m = J("type" to "text", "text" to "gấp")
        store.send(m)
        assertEquals(1, relay.posts.size)
        // ntfy has nothing left for today, but the computer is there.
        home.down = false
        store.near = false
        relay.code = 429
        store.send(J("type" to "text", "text" to "hết lượt"))
        assertEquals("hết lượt", home.got.last().getString("text"))
        home.down = true
        assertTrue(runCatching { store.send(J("type" to "text", "text" to "x")) }.exceptionOrNull()!!.message!!.contains("Hết lượt"))
    }

    /** The link comes back while the relay is still saying no: the computer was not tried yet, so it must be. */
    @Test fun aLinkThatReturnsWhileTheRelayRefusesIsUsed() {
        relay.code = 429
        store.near = false
        relay.onPost = { store.near = true }
        store.send(J("type" to "text", "text" to "vừa có lại"))
        assertEquals("vừa có lại", home.got.single().getString("text"))
    }

    @Test fun anIdleLinkAsksAgainWithoutHurry() {
        home.hold = 300
        start()
        until("near") { store.near }
        Thread.sleep(1500)
        assertTrue("${home.asked.size}", home.asked.size in 4..9)
        assertTrue(store.online)
    }

    @Test fun pairingTakesTheAddressAlong() {
        val k = Base64.getUrlEncoder().withoutPadding().encodeToString(raw)
        store.homeLast = 50
        assertTrue(store.pair("deskdive1|$k|https://ntfy.sh|https://a.trycloudflare.com"))
        assertEquals("https://a.trycloudflare.com" to 0L, store.home to store.homeLast)
        assertTrue(store.pair("deskdive1|$k|https://ntfy.sh|") && store.home == "")
        assertTrue(store.pair("deskdive1|$k|https://ntfy.sh") && store.home == "")
        assertTrue(store.pair("deskdive1|$k|https://ntfy.sh|http://plain") && store.home == "")
        assertFalse(store.pair("deskdive1|$k|https://ntfy.sh|https://a|b"))
    }
}
