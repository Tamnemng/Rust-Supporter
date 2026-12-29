package vn.deskdive.phone

import android.app.Application
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowNetwork
import org.robolectric.shadows.ShadowSystemClock
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.time.Duration
import java.util.Base64
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** Speaks enough of the relay's protocol on this machine: a stream that resumes, and posts. */
class FakeRelay : AutoCloseable {
    private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val url = "http://127.0.0.1:${server.localPort}"
    val kept = CopyOnWriteArrayList<Pair<String, String>>()
    val posts = CopyOnWriteArrayList<String>()
    val asked = CopyOnWriteArrayList<String>()
    val streams = CopyOnWriteArrayList<Socket>()
    @Volatile var onPost: () -> Unit = {}
    @Volatile var code = 200
    @Volatile var why = "{\"code\":42908,\"http\":429}"
    /** Its clock, in seconds. */
    @Volatile var clock = { System.currentTimeMillis() / 1000 }
    private val times = java.util.concurrent.ConcurrentHashMap<String, Long>()

    init { thread(isDaemon = true) { while (!server.isClosed) runCatching { server.accept().let { s -> thread(isDaemon = true) { runCatching { serve(s) } } } } } }

    private fun serve(s: Socket) {
        val r = s.getInputStream().bufferedReader(Charsets.ISO_8859_1)
        val first = r.readLine()
        val size = generateSequence { r.readLine() }.takeWhile { it.isNotEmpty() }.toList()
            .firstOrNull { it.startsWith("Content-Length:", true) }?.substringAfter(':')?.trim()?.toInt() ?: 0
        if (first.startsWith("POST")) {
            val body = CharArray(size).also { var n = 0; while (n < size) n += r.read(it, n, size - n) }
            onPost()
            if (code == 200) posts += String(body)
            val say = if (code == 200) "" else why
            s.getOutputStream().write("HTTP/1.1 $code X\r\nContent-Length: ${say.length}\r\nConnection: close\r\n\r\n$say".toByteArray())
            s.close()
            return
        }
        val since = first.substringAfter("since=").substringBefore(' ')
        asked += since
        s.getOutputStream().write("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"event\":\"open\",\"time\":${clock()}}\n".toByteArray())
        synchronized(this) {
            streams += s
            kept.drop(kept.indexOfFirst { it.first == since } + 1).forEach { say(s, it) }
        }
    }

    private fun say(s: Socket, m: Pair<String, String>) =
        s.getOutputStream().run { write((JSONObject().put("id", m.first).put("time", times[m.first]).put("event", "message").put("message", m.second).toString() + "\n").toByteArray()); flush() }

    @Synchronized fun post(body: String) {
        val m = "m${kept.size + 1}" to body
        times[m.first] = clock()
        kept += m
        streams.forEach { runCatching { say(it, m) } }
    }

    @Synchronized fun drop() { streams.forEach { it.close() }; streams.clear() }
    override fun close() { server.close(); drop() }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 35])
class LinkTest {
    private val app: Application get() = RuntimeEnvironment.getApplication()
    private val key = Key(ByteArray(32) { 7 })
    private val relay = FakeRelay()
    private lateinit var store: Store
    private val notes get() = app.getSystemService(NotificationManager::class.java)
    private var link: Link? = null

    private fun J(vararg p: Pair<String, Any>) = JSONObject().apply { p.forEach { put(it.first, it.second) } }
    private fun fresh() = Store::class.java.getDeclaredConstructor(Context::class.java).apply { isAccessible = true }.newInstance(app)
    private fun one(s: Store?) = Store::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, s)

    @Before fun pair() {
        app.getSharedPreferences("link", 0).edit()
            .putString("key", Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32) { 7 })).putString("relay", relay.url).commit()
        MainActivity.showing = null
        store = fresh()
        one(store)
        Notifier(app).channels()
    }

    @After fun end() {
        link?.stop()
        relay.close()
        one(null)
    }

    private fun start(): Link {
        val lock = app.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "t").apply { setReferenceCounted(false) }
        return Link(store, lock, { Notifier(app).flush() }, {}).also { link = it; it.restart() }
    }

    private fun until(what: String, ms: Long = 8000, f: () -> Boolean) {
        val end = System.nanoTime() + ms * 1_000_000
        while (!f()) { assertTrue("no $what", System.nanoTime() < end); Thread.sleep(10) }
    }

    private fun tell(j: JSONObject) = key.seal(Key.TO_PHONE, j.toString()).forEach(relay::post)
    private fun said(box: String = "assistant") = store.messages(box).map { it.text }
    /** What the link does with one message, without the network. */
    private var count = 0
    private fun arrive(vararg j: JSONObject, old: Boolean = false) {
        val m = if (j.size == 1 && !old) j[0] else J("type" to "batch", "old" to old, "items" to JSONArray(j.toList()))
        key.seal(Key.TO_PHONE, m.toString()).forEach { store.receive(key, "x${count++}", it) }
        Notifier(app).flush()
    }

    private fun shown(box: String): Notification? = notes.activeNotifications.firstOrNull { it.tag == box && it.id == 100 }?.notification
    private fun Notification.labels() = actions.orEmpty().map { it.title.toString() }
    private fun Notification.long() = extras.getCharSequence(Notification.EXTRA_BIG_TEXT).toString()
    private fun press(box: String, label: String, words: String? = null) {
        val a = shown(box)!!.actions.first { it.title == label }
        val i = Intent(shadowOf(a.actionIntent).savedIntent)
        if (words != null) RemoteInput.addResultsToIntent(a.remoteInputs, i, Bundle().apply { putCharSequence("text", words) })
        ActionReceiver().onReceive(app, i)
    }
    private fun sent() = relay.posts.map { JSONObject(key.open(Key.TO_PC, it)!!) }

    private fun card(status: String, rev: Int, vararg buttons: String, body: String = "TÓM TẮT\nLan hỏi\n\nSẼ GỬI CHO Lan Vu\nmai em gửi", copy: String = "mai em gửi", kind: String = "reply") =
        J("type" to "card", "task" to 1, "rev" to rev, "heading" to "💬 Gợi ý trả lời", "from" to "Lan Vu", "title" to "Lan hỏi file", "body" to body, "copy" to copy,
            "chat" to "Lan Vu", "status" to status, "kind" to kind, "mine" to false, "buttons" to JSONArray(buttons.map { JSONArray(listOf(it, "nút $it")) }))
    private val today = System.currentTimeMillis() - 60_000
    private fun msg(mid: Int, how: String, text: String, chat: String = "Lan Vu") = J("type" to "msg", "mid" to mid, "chat" to chat, "how" to how, "text" to text, "at" to today + mid)

    // ---- the stream ----

    @Test fun cutMessageArrivesOnceAndBadOnesAreSkipped() {
        val r = java.util.Random(3)
        val long = (1..9000).map { 'a' + r.nextInt(26) }.joinToString("")
        val parts = key.seal(Key.TO_PHONE, J("type" to "text", "text" to long).toString())
        assertTrue(parts.size > 2)
        start()
        until("stream") { relay.streams.size == 1 }
        relay.post("rác")
        key.seal(Key.TO_PHONE, "không phải json").forEach(relay::post)
        tell(J("type" to "batch", "items" to JSONArray().put(J("type" to "sessions")).put(5).put(J("type" to "text", "text" to "sau tin hỏng"))))
        until("the one after bad ones") { said() == listOf("sau tin hỏng") }
        relay.post(parts[0])
        until("first part") { store.last == relay.kept.last().first }
        relay.drop()
        until("a new stream", 1500) { relay.streams.size == 1 }
        assertEquals(relay.kept.last().first, relay.asked.last())
        parts.drop(1).forEach(relay::post)
        relay.post(parts.last()) // the computer posts a part again when it saw no answer
        tell(J("type" to "text", "text" to "cuối"))
        until("the rest") { "cuối" in said() }
        assertEquals(listOf("sau tin hỏng", long, "cuối"), said())
    }

    @Test fun killedAppNeitherLosesNorRepeats() {
        val r = java.util.Random(4)
        val parts = key.seal(Key.TO_PHONE, J("type" to "text", "text" to (1..6000).map { 'a' + r.nextInt(26) }.joinToString("")).toString())
        store.receive(key, "a1", parts[0])
        store.close()
        store = fresh()
        one(store)
        parts.drop(1).forEach { store.receive(key, "a2", it) }
        assertEquals(1, said().size)
        // Killed before the notification was shown: it is still due.
        assertEquals(listOf("assistant" to "done"), store.due())
        store.last = "all"
        parts.forEach { store.receive(key, "a1", it) }
        assertEquals(1, said().size)
    }

    @Test fun deadOrOldConnectionIsReplacedAtOnce() {
        val l = start()
        until("stream") { store.online }
        l.check()
        Thread.sleep(200)
        assertEquals(1, relay.asked.size)
        ShadowSystemClock.advanceBy(Duration.ofSeconds(71)) // no keepalive while the phone slept
        l.check()
        until("a new stream", 1500) { relay.asked.size == 2 }
        tell(J("type" to "text", "text" to "một lần"))
        until("message") { said().isNotEmpty() }
        Thread.sleep(200)
        assertEquals(listOf("một lần"), said())
    }

    @Test fun longSilenceAsksForEverythingAgain() {
        app.getSharedPreferences("link", 0).edit().putLong("linked", System.currentTimeMillis() - 13 * 3_600_000).commit()
        start()
        until("sync") { relay.posts.size >= 1 }
        assertEquals("sync", sent()[0].getString("type"))
        // From before the gap, so the phone had it already or it is no news. What came during the gap is, see messagesOfALongGapAreNews.
        tell(J("type" to "batch", "old" to true, "items" to JSONArray().put(msg(1, "in", "cũ").put("at", System.currentTimeMillis() - 14 * 3_600_000L)).put(card("waiting", 3, "send", "close"))))
        until("card") { shown("task:1") != null }
        assertNull(shown("chat:Lan Vu"))
    }

    @Test fun serviceFollowsTheNetwork() {
        val s = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        until("stream") { store.online }
        val calls = shadowOf(app.getSystemService(ConnectivityManager::class.java)).networkCallbacks.toList()
        val before = relay.asked.size
        calls.forEach { it.onAvailable(ShadowNetwork.newInstance(1)) }
        Thread.sleep(200)
        assertEquals(before, relay.asked.size)
        calls.forEach { it.onAvailable(ShadowNetwork.newInstance(2)) }
        until("a stream on the new network", 1500) { relay.asked.size == before + 1 }
        val alarm = shadowOf(app.getSystemService(android.app.AlarmManager::class.java)).nextScheduledAlarm!!
        assertEquals(LinkService.CHECK, shadowOf(alarm.operation).savedIntent.action)
        s.destroy()
        until("offline") { !store.online }
    }

    @Test fun updateStartsTheLinkAgain() {
        BootReceiver().onReceive(app, Intent(Intent.ACTION_MY_PACKAGE_REPLACED))
        assertEquals("remind", shadowOf(app).nextStartedService.action)
        store.apply(card("waiting", 1, "send", "close"))
        store.apply(msg(1, "in", "alo"))
        store.remind()
        Notifier(app).flush(quiet = true)
        assertNotNull(shown("task:1"))
        assertNotNull(shown("chat:Lan Vu"))
    }

    @Test fun heldSignOfLifeKeepsItsTime() {
        fun pong(n: Int) = J("type" to "pong", "version" to "0.3.0", "running" to n, "left" to 9, "locked" to (n == 1))
        val now = System.currentTimeMillis()
        // The relay's clock is an hour behind the phone's, and it held the first one for three hours.
        relay.clock = { (System.currentTimeMillis() - 3_600_000 - 3 * 3_600_000) / 1000 }
        tell(pong(1))
        relay.clock = { (System.currentTimeMillis() - 3_600_000) / 1000 }
        start()
        until("pong") { store.computer.running == 1 }
        assertEquals(now - 3 * 3_600_000.0, store.computer.at.toDouble(), 5000.0)
        assertTrue(store.computer.locked)
        val asked = System.currentTimeMillis()
        tell(pong(2))
        until("fresh pong") { store.computer.running == 2 }
        assertTrue(store.computer.at in asked..System.currentTimeMillis()) // counts as an answer, and is not in the future
        assertFalse(store.computer.locked)
        val at = store.computer.at
        relay.clock = { (System.currentTimeMillis() - 2 * 3_600_000) / 1000 }
        tell(pong(3))
        tell(J("type" to "text", "text" to "xong"))
        until("text") { said().isNotEmpty() }
        assertEquals(2 to at, store.computer.running to store.computer.at)
    }

    @Test fun busyRelayIsNotCalledAnEmptyDay() {
        relay.code = 429
        fun why() = runCatching { store.send(J("type" to "ping")) }.exceptionOrNull()!!.message!!
        assertTrue(why().contains("Hết lượt"))
        relay.why = "{\"code\":42901,\"http\":429}"
        assertFalse(why().contains("Hết lượt"))
    }

    // ---- the store ----

    @Test fun runsStartWhenTheComputerSaysSo() {
        val now = System.currentTimeMillis()
        fun list(vararg p: Pair<String, Any>) = store.apply(J("type" to "sessions", "folders" to JSONArray(), "items" to JSONArray().put(J("sid" to "a", "busy" to true, *p))))
        list("since" to now - 60_000)
        assertEquals(now - 60_000, store.session("a")!!.since)
        store.apply(J("type" to "session_busy", "sid" to "a", "busy" to false))
        assertEquals(0L, store.session("a")!!.since)
        store.apply(J("type" to "session_busy", "sid" to "a", "busy" to true, "since" to now + 9_000_000))
        assertTrue(store.session("a")!!.since in now..System.currentTimeMillis())
        list()
        assertEquals(0L, store.session("a")!!.since)
    }

    @Test fun version4GetsTheNewColumns() {
        store.writableDatabase.run { execSQL("DROP TABLE sessions"); execSQL("DROP TABLE msgs")
            execSQL("CREATE TABLE msgs(id INTEGER PRIMARY KEY, mid INTEGER UNIQUE, cid TEXT, box TEXT, how TEXT, text TEXT, at INTEGER)")
            execSQL("CREATE INDEX msgs_box ON msgs(box, at)")
            execSQL("INSERT INTO chats(name) VALUES('Lan Vu')")
            execSQL("INSERT INTO msgs(mid,box,how,text,at) VALUES(1,'chat:Lan Vu','in','giữ lại',2000)")
            execSQL("INSERT INTO msgs(cid,box,how,text,at) VALUES('c','task:1','fail',?,2000)", arrayOf("hai\ndòng\n⚠ máy đang khoá"))
            execSQL("CREATE TABLE sessions(sid TEXT PRIMARY KEY, name TEXT, cwd TEXT, live INTEGER, forked INTEGER, busy INTEGER, pos INTEGER)"); version = 4 }
        store.close()
        store = fresh()
        one(store)
        store.addSession("a", "x", "y", true, false, true, 0, 5)
        assertEquals(5L, store.session("a")!!.since)
        assertEquals("giữ lại", store.chats().single().last!!.text)
        // The reason used to stand in the text, from where it could be sent along.
        assertEquals("hai\ndòng" to "máy đang khoá", store.messages("task:1").single().run { text to why })
        threads()
    }

    /** An upgraded store keeps messages apart by thread, with the old ones still in the channel. */
    private fun threads() {
        val was = store.messages("chat:Lan Vu").size
        store.apply(msg(70, "in", "Minh Do: trong thread").put("thread", "C1:1.5"))
        assertEquals(listOf("Minh Do: trong thread"), store.messages("chat:Lan Vu", thread = "C1:1.5").map { it.text })
        assertEquals(was + 1, store.messages("chat:Lan Vu").size)
    }

    @Test fun messagesSayWhenByTheRelaysClock() {
        relay.clock = { System.currentTimeMillis() / 1000 - 600 }
        start()
        until("a stream") { store.ahead > 0 }
        store.send(J("type" to "ping"))
        val at = sent().last().getLong("at")
        assertTrue("$at", System.currentTimeMillis() - at in 595_000..605_000)
    }

    @Test fun batchGivesOneChange() {
        var n = 0
        store.onChange = { n++ }
        arrive(*(1..40).map { msg(it, "in", "tin $it") }.toTypedArray())
        assertEquals(1, n)
        assertEquals(40, store.chats()[0].unread)
        assertEquals("tin 40", store.chats()[0].last!!.text)
        store.onChange = null
    }

    @Test fun version3KeepsItsData() {
        store.close()
        app.deleteDatabase("chat.db")
        // As version 0.2.0 made it.
        app.openOrCreateDatabase("chat.db", 0, null).use {
            it.execSQL("CREATE TABLE chats(name TEXT PRIMARY KEY, auto INTEGER DEFAULT 0, direct INTEGER DEFAULT 1, unread INTEGER DEFAULT 0)")
            it.execSQL("CREATE TABLE sessions(sid TEXT PRIMARY KEY, name TEXT, cwd TEXT, live INTEGER, forked INTEGER, busy INTEGER, pos INTEGER)")
            it.execSQL("CREATE TABLE msgs(id INTEGER PRIMARY KEY, mid INTEGER UNIQUE, cid TEXT, box TEXT, how TEXT, text TEXT, at INTEGER)")
            it.execSQL("CREATE INDEX msgs_box ON msgs(box, at)")
            it.execSQL("CREATE TABLE tasks(id INTEGER PRIMARY KEY, json TEXT, at INTEGER, seen INTEGER DEFAULT 0)")
            it.execSQL("INSERT INTO chats VALUES('Lan Vu',1,1,2)")
            it.execSQL("INSERT INTO msgs(mid,box,how,text,at) VALUES(5,'chat:Lan Vu','in','tin cũ',?)", arrayOf(today))
            it.execSQL("INSERT INTO tasks VALUES(1,?,3000,0)", arrayOf(card("waiting", 2, "close").toString()))
            it.version = 3
        }
        app.getSharedPreferences("link", 0).edit().putBoolean("synced", true).putString("last", "abc").commit()
        store = fresh()
        one(store)
        assertTrue(store.needsSync())
        assertNotNull(store.key)
        assertEquals("abc", store.last)
        assertEquals("tin cũ", store.chats().single().last!!.text)
        assertEquals(2, store.chats()[0].unread)
        arrive(msg(5, "in", "tin cũ"), card("waiting", 2, "close"), J("type" to "thread", "key" to "C1:1.5", "chat" to "dev", "title" to "x", "auto" to true, "at" to 5), old = true)
        assertEquals(1, store.messages("chat:Lan Vu").size)
        threads()
        assertEquals(3000, store.task(1)!!.at)
        assertTrue(store.thread("C1:1.5")!!.auto)
        assertEquals(0, notes.activeNotifications.count { it.id == 100 })
    }

    @Test fun oldMessagesDoNotPileUp() {
        val now = System.currentTimeMillis()
        store.batch {
            for (i in 1..900) store.put("session:a", "tool", "Bash\t$i", at = now + i)
            store.put("assistant", "note", "rất cũ", at = now - 100 * 86_400_000L)
        }
        arrive(J("type" to "status", "text" to "x"))
        assertEquals(300, store.messages("session:a", 1000).size)
        assertEquals("Bash\t900", store.messages("session:a").last().text)
        assertEquals(listOf<String>(), said())
    }

    @Test fun aSignOfLifeBehindAMessageHoldsNothingBack() {
        start(); until("stream") { relay.streams.size == 1 && store.online }
        val m = JSONObject().put("id", "m1").put("time", System.currentTimeMillis() / 1000).put("event", "message").put("message", key.seal(Key.TO_PHONE, msg(1, "in", "Gấp anh ơi").toString()).single())
        relay.streams[0].getOutputStream().run { write("$m\n{\"event\":\"keepalive\"}\n".toByteArray()); flush() }
        until("notification") { shown("chat:Lan Vu") != null }
    }

    @Test fun aLongGapAlsoAsksWhatStillRuns() {
        app.getSharedPreferences("link", 0).edit().putBoolean("synced", true).putLong("linked", System.currentTimeMillis() - 13 * 3_600_000L).commit()
        start(); until("both") { sent().map { it.getString("type") }.containsAll(listOf("sync", "sessions")) }
    }

    @Test fun version6KeepsEverything() {
        store.close(); app.deleteDatabase("chat.db")
        // As version 0.3.0 made it.
        app.openOrCreateDatabase("chat.db", 0, null).use {
            it.execSQL("CREATE TABLE chats(name TEXT PRIMARY KEY, auto INTEGER DEFAULT 0, direct INTEGER DEFAULT 1, unread INTEGER DEFAULT 0)")
            it.execSQL("CREATE TABLE sessions(sid TEXT PRIMARY KEY, name TEXT, cwd TEXT, live INTEGER, forked INTEGER, busy INTEGER, pos INTEGER, since INTEGER DEFAULT 0)")
            it.execSQL("CREATE TABLE msgs(id INTEGER PRIMARY KEY, mid INTEGER UNIQUE, cid TEXT, box TEXT, how TEXT, text TEXT, at INTEGER, why TEXT DEFAULT '', wire TEXT DEFAULT '', thread TEXT DEFAULT '', fresh INTEGER DEFAULT 0)")
            it.execSQL("CREATE INDEX msgs_box ON msgs(box, at)"); it.execSQL("CREATE INDEX msgs_thread ON msgs(thread, fresh)"); it.execSQL("CREATE INDEX msgs_cid ON msgs(cid)")
            it.execSQL("CREATE TABLE tasks(id INTEGER PRIMARY KEY, json TEXT, at INTEGER, seen INTEGER DEFAULT 0)")
            it.execSQL("CREATE TABLE threads(key TEXT PRIMARY KEY, chat TEXT, title TEXT, auto INTEGER DEFAULT 0, at INTEGER)")
            it.execSQL("CREATE TABLE parts(mid TEXT, n INTEGER, data BLOB, at INTEGER, PRIMARY KEY(mid, n))")
            it.execSQL("CREATE TABLE taken(mid TEXT PRIMARY KEY, at INTEGER)"); it.execSQL("CREATE TABLE due(box TEXT PRIMARY KEY, channel TEXT)")
            it.execSQL("INSERT INTO chats VALUES('Lan Vu',1,1,2)"); it.execSQL("INSERT INTO sessions VALUES('a','Tên','D:\\x',1,0,1,0,5)")
            it.execSQL("INSERT INTO msgs(mid,cid,box,how,text,at,why,wire,thread,fresh) VALUES(5,'c','chat:Lan Vu','fail','tin',?,'máy khoá','{}','C1:1.5',1)", arrayOf(today))
            it.execSQL("INSERT INTO msgs(cid,box,how,text,at,wire) VALUES('d','assistant','me','đã gửi rồi',?,'{}')", arrayOf(today))
            it.execSQL("INSERT INTO tasks VALUES(1,?,3000,0)", arrayOf(card("waiting", 2, "close").toString()))
            it.execSQL("INSERT INTO threads VALUES('C1:1.5','Lan Vu','t',1,9)"); it.execSQL("INSERT INTO taken VALUES('z',9)"); it.execSQL("INSERT INTO due VALUES('task:1','ask')")
            it.version = 6
        }
        store = fresh(); one(store)
        store.messages("chat:Lan Vu").single().run { assertEquals(listOf("fail", "tin", "máy khoá", "{}"), listOf(how, text, why, wire)) }
        assertEquals("me", store.messages("assistant").single().how) // what the old version sent is not called lost
        assertEquals(listOf(2, 5L, 3000L, true), listOf(store.chats().single().unread, store.session("a")!!.since, store.task(1)!!.at, store.thread("C1:1.5")!!.auto))
        assertEquals(listOf("task:1" to "ask"), store.due())
        assertEquals(1, store.readableDatabase.rawQuery("SELECT * FROM taken", null).use { it.count })
    }

    // ---- the shade ----

    @Test fun settledCardLeavesTheShade() {
        for (status in listOf("closed", "fixing")) {
            arrive(card("waiting", if (status == "closed") 1 else 3, "send", "close"))
            assertEquals("ask", shown("task:1")!!.channelId)
            arrive(card(status, if (status == "closed") 2 else 4, "close"))
            assertNull(shown("task:1"))
        }
        arrive(card("waiting", 5, "send", "close"))
        arrive(J("type" to "open", "tasks" to JSONArray()), old = true)
        assertNull(shown("task:1"))
    }

    @Test fun quietThingsNeverNotify() {
        arrive(J("type" to "events", "sid" to "s", "task" to 1, "items" to JSONArray().put(J("how" to "tool", "text" to "Bash\tls"))))
        arrive(J("type" to "pong", "version" to "0.3.0", "running" to 1, "left" to 200))
        arrive(J("type" to "thread", "key" to "C1:1", "chat" to "dev", "title" to "x", "auto" to false, "at" to 5))
        assertEquals(0, notes.activeNotifications.size)
    }

    @Test fun oneRingAndOneHeadingForMany() {
        arrive(msg(1, "in", "a"), msg(2, "in", "b"), msg(3, "in", "c", "Ny Le"), card("waiting", 1, "send", "close"))
        val on = notes.activeNotifications.map { it.notification }
        assertEquals(1, on.count { it.group == it.channelId && it.flags and Notification.FLAG_GROUP_SUMMARY == 0 && it.groupAlertBehavior == Notification.GROUP_ALERT_ALL })
        assertEquals(1, on.count { it.flags and Notification.FLAG_GROUP_SUMMARY != 0 && it.channelId == "chat" })
        assertEquals(Notification.VISIBILITY_PRIVATE, shown("chat:Ny Le")!!.visibility)
        assertEquals("Có tin nhắn mới", shown("chat:Ny Le")!!.publicVersion.extras.getCharSequence(Notification.EXTRA_TEXT).toString())
        Notifier.clear(app, "chat:Ny Le")
        assertNotNull(shown("chat:Lan Vu"))
        Notifier.clear(app, "chat:Lan Vu")
        assertEquals(listOf("task:1"), notes.activeNotifications.map { it.tag })
    }

    @Test fun buttonSendsTheActionOnce() {
        arrive(card("waiting", 7, "send", "close"))
        val n = shown("task:1")!!
        assertEquals(listOf("nút send", "nút close", "Nhắn thêm"), n.labels())
        assertTrue(n.long(), n.long().contains("SẼ GỬI CHO Lan Vu\nmai em gửi"))
        if (Build.VERSION.SDK_INT >= 31) assertTrue(n.actions.all { it.isAuthenticationRequired })
        press("task:1", "nút send")
        until("post") { relay.posts.size == 1 }
        val j = sent()[0]
        assertEquals(listOf("action", 1, 7, "send"), listOf(j.getString("type"), j.getInt("task"), j.getInt("rev"), j.getString("action")))
        until("waiting text") { shown("task:1")!!.long().startsWith("Đã chuyển") }
        assertEquals(listOf<String>(), shown("task:1")!!.labels())
        assertEquals("❯ nút send", said("task:1").last())
    }

    @Test fun replyInTheShade() {
        arrive(card("waiting", 7, "approve", "send", "close"), msg(1, "in", "alo"))
        press("task:1", "Nhắn thêm", "nói là chiều nay")
        until("post") { relay.posts.size == 1 }
        press("chat:Lan Vu", "Trả lời", "dạ em đây")
        until("post") { relay.posts.size == 2 }
        val (a, b) = sent()
        assertEquals(listOf("text", 1, "nói là chiều nay"), listOf(a.getString("type"), a.getInt("task"), a.getString("text")))
        assertEquals(listOf("send", "Lan Vu", "dạ em đây"), listOf(b.getString("type"), b.getString("chat"), b.getString("text")))
        assertEquals("wait", store.messages("chat:Lan Vu").last().how)
        arrive(msg(2, "me", "dạ em đây").put("cid", b.getString("id")))
        assertEquals(listOf("alo", "dạ em đây"), said("chat:Lan Vu"))
        assertNull(shown("chat:Lan Vu"))
    }

    @Test fun failedSendSaysSoAndCanBeRepeated() {
        arrive(msg(1, "in", "alo"))
        relay.code = 429
        press("chat:Lan Vu", "Trả lời", "dạ em đây")
        until("failure") { shown("chat:Lan Vu")!!.labels().contains("Gửi lại") }
        assertEquals("ask", shown("chat:Lan Vu")!!.channelId)
        assertEquals("fail", store.messages("chat:Lan Vu").last().how)
        assertTrue(store.messages("chat:Lan Vu").last().why.contains("Hết lượt gửi"))
        relay.code = 200
        press("chat:Lan Vu", "Gửi lại")
        until("post") { relay.posts.size == 1 }
        assertEquals("dạ em đây", sent()[0].getString("text"))
        assertEquals(listOf("alo", "dạ em đây"), said("chat:Lan Vu"))
        // The computer could not type it into Slack.
        arrive(J("type" to "fail", "cid" to sent()[0].getString("id"), "chat" to "Lan Vu", "error" to "máy đang khoá"))
        assertEquals("ask", shown("chat:Lan Vu")!!.channelId)
        assertTrue(store.messages("chat:Lan Vu").last().why.contains("máy đang khoá"))
    }

    @Test @Config(sdk = [29]) fun lockedPhoneDoesNothing() {
        arrive(card("waiting", 7, "send", "close"))
        shadowOf(app.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(true)
        press("task:1", "nút send")
        until("word") { shown("task:1")!!.long().contains("Mở khoá") }
        assertEquals(0, relay.posts.size)
        shadowOf(app.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
        press("task:1", "nút send")
        until("post") { relay.posts.size == 1 }
    }

    @Test fun aStepOnTheComputerIsAllowedFromTheShade() {
        arrive(card("asking", 7, "allow:91", "deny:91", "close", body = "CÂU HỎI\nBấm phím Enter\nỞ cửa sổ: Ghi chú", copy = ""))
        assertEquals("ask", shown("task:1")!!.channelId)
        assertEquals(listOf("nút allow:91", "nút deny:91"), shown("task:1")!!.labels())
        assertTrue(shown("task:1")!!.long().contains("Bấm phím Enter\nỞ cửa sổ: Ghi chú"))
        press("task:1", "nút allow:91")
        until("post") { relay.posts.size == 1 }
        assertEquals(listOf("action", 1, "allow:91"), sent()[0].let { listOf(it.getString("type"), it.getInt("task"), it.getString("action")) })
        // The next step asks again although the first was allowed; one too long to read here is only allowed in the app.
        arrive(card("asking", 7, "allow:92", "deny:92", "close", body = "CÂU HỎI\nDán: " + "chữ ".repeat(400), copy = ""))
        assertEquals(listOf("Mở app để xem", "nút deny:92"), shown("task:1")!!.labels())
        assertTrue(shadowOf(shown("task:1")!!.actions[0].actionIntent).isActivityIntent)
        press("task:1", "nút deny:92")
        until("post") { relay.posts.size == 2 }
        assertEquals("deny:92", sent()[1].getString("action"))
    }

    @Test fun longTextAndPushOpenTheApp() {
        val long = "một câu rất dài ".repeat(40).trim()
        arrive(card("waiting", 1, "approve", "send", "close", body = "PLAN\n$long\n\nSẼ GỬI CHO Lan Vu\n$long", copy = long))
        assertEquals(listOf("Mở app để xem", "nút close", "Nhắn thêm"), shown("task:1")!!.labels())
        arrive(card("waiting", 2, "approve", "send", "close", body = "PLAN\n$long\n\nSẼ GỬI CHO Lan Vu\nok", copy = "ok"))
        assertEquals(listOf("Mở app để xem", "nút send", "Nhắn thêm"), shown("task:1")!!.labels())
        assertTrue(shown("task:1")!!.long().startsWith("SẼ GỬI CHO Lan Vu\nok"))
        arrive(card("fixed", 3, "push", "close", body = "KẾT QUẢ\nxong", copy = "", kind = "fix"))
        val n = shown("task:1")!!
        assertEquals("done", n.channelId)
        assertEquals(listOf("Mở app để xem", "nút close", "Nhắn thêm"), n.labels())
        assertTrue(shadowOf(n.actions[0].actionIntent).isActivityIntent)
        press("task:1", "Nhắn thêm", "Push đi!")
        until("word") { shown("task:1")!!.long().contains("xác nhận") }
        assertEquals(0, relay.posts.size)
    }
}
