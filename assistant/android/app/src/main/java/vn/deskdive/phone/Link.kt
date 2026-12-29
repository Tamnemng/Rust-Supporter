package vn.deskdive.phone

import android.os.PowerManager
import android.os.SystemClock.elapsedRealtime
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/**
 * What comes from the computer: straight from it while its address works, else over the relay. A connection that may be dead is not waited for: `restart` starts a new one at once and the
 * old one, which can hang in a network that is gone, is left to end by itself. The store drops what arrives twice.
 */
class Link(private val store: Store, private val awake: PowerManager.WakeLock, private val news: () -> Unit, private val state: () -> Unit) {
    private val turn = AtomicInteger()
    @Volatile private var open: HttpURLConnection? = null
    @Volatile private var heard = 0L
    @Volatile private var resting = false

    fun restart() {
        val mine = turn.incrementAndGet()
        val old = open
        heard = elapsedRealtime()
        resting = false
        thread(name = "link") { loop(mine) }
        thread { old?.disconnect() }
    }

    /** Cheap. Call it whenever the phone wakes or a network may work again. */
    fun check() {
        if (resting || elapsedRealtime() - heard > QUIET) restart()
        else if (store.online) store.linked()
    }

    fun stop() {
        turn.incrementAndGet()
        thread { open?.disconnect() }
        store.near = false
        online(false)
    }

    private fun online(on: Boolean) {
        if (store.online == on) return
        store.online = on
        state()
    }

    private fun loop(mine: Int) {
        var wait = 0L
        while (turn.get() == mine) {
            val began = elapsedRealtime()
            heard = began
            // The phone may fall asleep again before the connection stands.
            awake.acquire(15_000)
            runCatching { if (!direct(mine)) listen(mine) }
            if (turn.get() == mine) store.near = false
            if (turn.get() != mine) return
            online(false)
            if (awake.isHeld) awake.release()
            if (elapsedRealtime() - began > 60_000) wait = 0
            resting = true
            Thread.sleep(wait)
            if (turn.get() != mine) return
            resting = false
            wait = (wait * 2).coerceIn(1_000, 30_000)
        }
    }

    /**
     * Asks the computer itself for news, again and again; it answers once there is some. False when it cannot be reached,
     * throws when that stops working. What the phone then misses here it finds at the next question.
     */
    private fun direct(mine: Int): Boolean {
        val key = store.key ?: return true
        if (store.home.isEmpty()) return false
        news() // left over when the app was killed
        if (!runCatching { ask(mine, key, true) }.getOrDefault(false)) return false
        if (turn.get() != mine) return true
        store.near = true
        online(true)
        // What waited there may have put an older state over a newer one that came over the relay.
        val missed = store.linked() || store.strayed
        store.strayed = false
        val sync = store.needsSync() || missed
        thread { if (sync) store.reload(missed); store.agendaResend() }
        while (turn.get() == mine) if (!ask(mine, key, false)) throw IOException()
        return true
    }

    /** One question. `first` is answered at once, to see whether there is anybody. */
    private fun ask(mine: Int, key: Key, first: Boolean): Boolean {
        val c = URL("${store.home}/${key.topic("home")}/down?since=${store.homeLast}${if (first) "&wait=0" else ""}").openConnection() as HttpURLConnection
        open = c
        c.connectTimeout = 6_000
        c.readTimeout = if (first) 10_000 else QUIET.toInt()
        // Awake until the question is out. Without one nothing can wake the phone.
        awake.acquire(3_000)
        try {
            if (c.responseCode != 200) return false
            awake.acquire(10_000)
            // Read to its end, so that the same connection serves the next question.
            val lines = c.inputStream.bufferedReader().use { it.readLines() }.map(::JSONObject)
            if (turn.get() != mine) return true
            val hello = lines.firstOrNull()?.takeIf { it.optString("event") == "open" } ?: return false
            heard = elapsedRealtime()
            val ahead = System.currentTimeMillis() - hello.getLong("time") * 1000
            store.ahead = ahead
            for (v in lines.drop(1)) store.receive(key, v.getString("id"), v.optString("message"), v.optLong("time"), ahead, true)
            if (lines.size > 1) news()
            if (!first) store.linked()
            return true
        } catch (e: Exception) {
            c.disconnect()
            throw e
        }
    }

    /** From the relay back to the computer itself, as soon as that works again. */
    private fun retry(mine: Int) = thread {
        val key = store.key ?: return@thread
        val ok = runCatching {
            val c = URL("${store.home}/${key.topic("home")}/ok").openConnection() as HttpURLConnection
            c.connectTimeout = 6_000
            c.readTimeout = 6_000
            try { c.responseCode == 200 } finally { c.disconnect() }
        }.getOrDefault(false)
        if (ok && turn.get() == mine) restart()
    }

    private fun listen(mine: Int) {
        val key = store.key ?: return
        news() // left over when the app was killed
        val since = URLEncoder.encode(store.last, "UTF-8")
        val c = URL("${store.relay}/${key.topic(Key.TO_PHONE)}/json?since=$since").openConnection() as HttpURLConnection
        open = c
        try {
            c.connectTimeout = 10_000
            c.readTimeout = QUIET.toInt()
            // A compressed stream could hold lines back.
            c.setRequestProperty("Accept-Encoding", "identity")
            c.inputStream.bufferedReader().use { r ->
                var first = true
                var ahead = 0L
                var pending = false
                var tried = elapsedRealtime()
                while (true) {
                    val line = r.readLine() ?: return
                    if (turn.get() != mine) return
                    heard = elapsedRealtime()
                    if (store.home.isNotEmpty() && heard - tried > RETRY) { tried = heard; retry(mine) }
                    if (first) {
                        first = false
                        store.strayed = store.home.isNotEmpty()
                        online(true)
                        val missed = store.linked()
                        val sync = store.needsSync() || missed
                        thread { if (sync) store.reload(missed); store.agendaResend() }
                        if (awake.isHeld) awake.release()
                    }
                    val v = runCatching { JSONObject(line) }.getOrNull() ?: continue
                    // Written at this moment, unlike a message, so it tells how the two clocks differ.
                    if (v.optString("event") == "open" && v.has("time")) {
                        ahead = System.currentTimeMillis() - v.getLong("time") * 1000
                        store.ahead = ahead
                    }
                    if (v.optString("event") != "message") {
                        // A sign of life behind the last message had held its news back.
                        if (pending && !r.ready()) { pending = false; news() }
                        continue
                    }
                    awake.acquire(10_000)
                    val home = store.home
                    try {
                        store.receive(key, v.getString("id"), v.optString("message"), v.optLong("time", System.currentTimeMillis() / 1000), ahead)
                        // While older messages are still coming in, wait and ring once for all of them.
                        pending = r.ready()
                        if (!pending) news()
                        if (store.home != home) retry(mine)
                    } finally {
                        if (awake.isHeld) awake.release()
                    }
                }
            }
        } finally {
            c.disconnect()
        }
    }

    private companion object {
        /** The relay writes something every 45 seconds. */
        const val QUIET = 70_000L
        const val RETRY = 60_000L
    }
}
