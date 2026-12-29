package vn.deskdive.phone

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import android.util.LruCache
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID

/** how: in, me, auto, wait (being sent), fail, claude, note (from the assistant), tool ("Name\targument" of a step Claude took) */
class Msg(val how: String, val text: String, val at: Long, val id: Long = 0, val cid: String = "", val why: String = "",
    /** When the relay took it, 0 while it has not. */
    val left: Long = 1, val wire: String = "")
/**
 * The owner's last choice on a card as it now stands, for as long as the computer has not answered it.
 * `left` is when the relay took it, 0 for not yet. Kept with the message, so it outlives the screen and the app.
 */
class Tap(val action: String, val at: Long, val left: Long, val why: String, val stage: Stage) {
    enum class Stage { LEAVING, WAITING, SILENT, FAILED }
}
/** How much of the Claude plan is used. `at` is the computer's time, `got` this phone's. `note` says why nothing is known. */
class Usage(val at: Long, val got: Long, val limits: List<Limit>, val note: String)
class Limit(val name: String, val pct: Int, val resets: Long)
/** How full the context of a session is. */
data class Room(val used: Long, val max: Long, val model: String) { val pct get() = if (max > 0 && used > 0) (used * 100 / max).toInt().coerceIn(0, 100) else -1 }
/** One Slack thread of a channel. The owner chooses which ones are answered automatically. */
class SlackThread(val key: String, val chat: String, val title: String, val auto: Boolean, val at: Long, val unread: Int)
/** What the computer last said about itself. `at` is when the relay got it, by this phone's clock, 0 for never; `heard` the same for any word from it. */
class Computer(val at: Long, val heard: Long, val version: String, val running: Int, val left: Int, val locked: Boolean)
class Chat(val name: String, val auto: Boolean, val direct: Boolean, val unread: Int, val last: Msg?)
class Session(val sid: String, val name: String, val cwd: String, val live: Boolean, val forked: Boolean, val busy: Boolean, val since: Long = 0, val unread: Int = 0) {
    val folder get() = cwd.trimEnd('\\', '/').substringAfterLast('\\').substringAfterLast('/')
}
class Task(val id: Int, val json: JSONObject, val at: Long, val seen: Boolean) {
    val status: String get() = json.optString("status")
    val open get() = status != "closed"
    val waits get() = status in listOf("waiting", "asking", "fixed")
}

class Store private constructor(context: Context) : SQLiteOpenHelper(context, "chat.db", null, 9) {
    private val prefs = context.getSharedPreferences("link", Context.MODE_PRIVATE)
    val agenda = Agenda(this)
    val team = Team(this)
    @Volatile var online = false
        set(v) { if (field != v) { field = v; onChange?.invoke() } }
    @Volatile var onChange: (() -> Unit)? = null
    /** The screens ask for every card on every change, and parsing them is the slow part. */
    private val cards = LruCache<String, JSONObject>(200)
    private var received = 0

    // Screens keep reading while the link writes.
    init { setWriteAheadLoggingEnabled(true) }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE chats(name TEXT PRIMARY KEY, auto INTEGER DEFAULT 0, direct INTEGER DEFAULT 1, unread INTEGER DEFAULT 0)")
        db.execSQL("CREATE TABLE sessions(sid TEXT PRIMARY KEY, name TEXT, cwd TEXT, live INTEGER, forked INTEGER, busy INTEGER, pos INTEGER, since INTEGER DEFAULT 0)")
        // box is "chat:<name>", "task:<id>", "session:<id>" or "assistant"
        db.execSQL("CREATE TABLE msgs(id INTEGER PRIMARY KEY, mid INTEGER UNIQUE, cid TEXT, box TEXT, how TEXT, text TEXT, at INTEGER, why TEXT DEFAULT '', wire TEXT DEFAULT '', thread TEXT DEFAULT '', fresh INTEGER DEFAULT 0, gone INTEGER DEFAULT 1)")
        db.execSQL("CREATE INDEX msgs_box ON msgs(box, at)")
        db.execSQL("CREATE INDEX msgs_thread ON msgs(thread, fresh)")
        db.execSQL("CREATE TABLE tasks(id INTEGER PRIMARY KEY, json TEXT, at INTEGER, seen INTEGER DEFAULT 0)")
        version4(db)
        version7(db)
        Agenda.create(db)
        Team.create(db)
    }

    private fun version7(db: SQLiteDatabase) = db.execSQL("CREATE TABLE IF NOT EXISTS rooms(box TEXT PRIMARY KEY, used INTEGER, max INTEGER, model TEXT, at INTEGER)")

    /** What had not left when the app was killed is not on its way any more. Sent again it is the same message, so it counts once. */
    override fun onOpen(db: SQLiteDatabase) {
        db.execSQL("UPDATE msgs SET how='fail', why='app bị tắt trước khi gửi xong' WHERE gone=0 AND how IN ('me','wait')")
        Team.opened(db)
    }

    private fun version4(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE IF NOT EXISTS threads(key TEXT PRIMARY KEY, chat TEXT, title TEXT, auto INTEGER DEFAULT 0, at INTEGER)")
        db.execSQL("CREATE INDEX msgs_cid ON msgs(cid)")
        // Pieces of a message whose rest has not come, messages already taken, and boxes whose notification is not shown yet.
        db.execSQL("CREATE TABLE parts(mid TEXT, n INTEGER, data BLOB, at INTEGER, PRIMARY KEY(mid, n))")
        db.execSQL("CREATE TABLE taken(mid TEXT PRIMARY KEY, at INTEGER)")
        db.execSQL("CREATE TABLE due(box TEXT PRIMARY KEY, channel TEXT)")
    }

    override fun onUpgrade(db: SQLiteDatabase, old: Int, new: Int) {
        if (old >= 3) {
            if (old == 3) version4(db)
            if (old < 5) db.execSQL("ALTER TABLE sessions ADD COLUMN since INTEGER DEFAULT 0")
            if (old < 6) {
                db.execSQL("ALTER TABLE msgs ADD COLUMN why TEXT DEFAULT ''")
                db.execSQL("ALTER TABLE msgs ADD COLUMN wire TEXT DEFAULT ''")
                db.execSQL("ALTER TABLE msgs ADD COLUMN thread TEXT DEFAULT ''")
                db.execSQL("ALTER TABLE msgs ADD COLUMN fresh INTEGER DEFAULT 0")
                db.execSQL("CREATE INDEX msgs_thread ON msgs(thread, fresh)")
                // Reasons used to stand behind the text, where they could be sent along with it.
                db.execSQL("UPDATE msgs SET why=substr(text, instr(text, char(10)||'⚠ ')+3), text=substr(text, 1, instr(text, char(10)||'⚠ ')-1) WHERE how='fail' AND instr(text, char(10)||'⚠ ')>0")
            }
            if (old < 7) {
                db.execSQL("ALTER TABLE msgs ADD COLUMN gone INTEGER DEFAULT 1")
                version7(db)
            }
            Agenda.create(db)
            Team.create(db)
        } else {
            listOf("messages", "chats", "msgs", "tasks", "sessions").forEach { db.execSQL("DROP TABLE IF EXISTS $it") }
            onCreate(db)
        }
        prefs.edit().putBoolean("synced", false).apply()
    }

    val key get() = prefs.getString("key", null)?.let(Key::parse)
    val relay get() = prefs.getString("relay", "")!!
    /** The computer's own address, "" while unknown. It changes whenever the computer starts anew. */
    val home get() = prefs.getString("home", "")!!
    /** The last message fetched there. */
    var homeLast: Long
        get() = prefs.getLong("home_last", 0)
        set(v) = prefs.edit().putLong("home_last", v).apply()
    /** Messages came over the relay since the last time they came from there, so what still waits there may be older. */
    var strayed: Boolean
        get() = prefs.getBoolean("strayed", false)
        set(v) = prefs.edit().putBoolean("strayed", v).apply()
    /** That address works right now. */
    @Volatile var near = false
    /** What the computer says about the newest app it has, as JSON. */
    val app get() = prefs.getString("app", "")!!
    val full get() = prefs.getBoolean("full", false)
    val autopilot get() = prefs.getBoolean("autopilot", false)
    val autoAll get() = prefs.getBoolean("auto_all", false)
    val status get() = prefs.getString("status", "")!!
    var last: String
        get() = prefs.getString("last", "all")!!
        set(v) = prefs.edit().putString("last", v).apply()

    /** When everything was last asked for and last came, 0 for not since the app started. */
    @Volatile var syncAt = 0L
    @Volatile var syncedAt = 0L
        private set
    /** When the computer last listed its sessions. */
    val listedAt get() = prefs.getLong("listed", 0)
    /** How many ms this phone's clock is ahead of the relay's, as far as known. */
    var ahead: Long
        get() = prefs.getLong("ahead", 0)
        set(v) = prefs.edit().putLong("ahead", v).apply()

    private var syncing = false

    /** True once, when the screens have to be filled from the computer. Whoever asks for it then tells `synced` how it went. */
    @Synchronized fun needsSync(): Boolean {
        readableDatabase // runs a pending upgrade first
        if (syncing || key == null || prefs.getBoolean("synced", false)) return false
        syncing = true
        return true
    }

    @Synchronized fun synced(out: Boolean) {
        syncing = false
        if (!out) syncAt = 0
        prefs.edit().putBoolean("synced", out).apply()
    }

    /** Accepts the text of the QR code shown by "deskdive-assistant pair". */
    fun pair(code: String): Boolean {
        val p = code.trim().split("|")
        if (p.size !in 3..4 || p[0] != "deskdive1" || !p[2].startsWith("https://")) return false
        if (runCatching { Key.parse(p[1]) }.isFailure) return false
        prefs.edit().putString("key", p[1]).putString("relay", p[2].trimEnd('/'))
            .putString("home", p.getOrElse(3) { "" }.takeIf { it.startsWith("https://") } ?: "").putLong("home_at", 0).putLong("home_last", 0)
            .putString("last", "all").putBoolean("synced", false).remove("pc_time").remove("pc_heard").commit()
        syncing = false
        return true
    }

    internal fun run(sql: String, vararg a: Any?) = writableDatabase.execSQL(sql, a)
    internal fun <T> rows(sql: String, vararg a: String, f: (Cursor) -> T): List<T> =
        readableDatabase.rawQuery(sql, a).use { c -> buildList { while (c.moveToNext()) add(f(c)) } }

    /** Everything inside is saved together, and the screens are told once. */
    fun <T> batch(f: () -> T): T {
        val db = writableDatabase
        if (db.inTransaction()) return f()
        db.beginTransactionNonExclusive()
        val out = try { f().also { db.setTransactionSuccessful() } } finally { db.endTransaction() }
        onChange?.invoke()
        return out
    }

    fun put(box: String, how: String, text: String, at: Long = System.currentTimeMillis(), mid: Long? = null, cid: String? = null, wire: String = ""): Boolean = batch {
        val v = ContentValues().apply { put("mid", mid); put("cid", cid); put("box", box); put("how", how); put("text", text); put("at", at); put("wire", wire) }
        writableDatabase.insertWithOnConflict("msgs", null, v, SQLiteDatabase.CONFLICT_IGNORE) != -1L
    }

    /** Every message says when it was made, by the relay's clock. One that is sent again stays the same message. */
    private fun stamp(j: JSONObject): JSONObject {
        if (!j.has("id")) j.put("id", newId())
        if (!j.has("at")) j.put("at", System.currentTimeMillis() - ahead)
        return j
    }

    private fun waits(j: JSONObject) = if (j.optString("type") == "send") "wait" else "me"

    /** The owner's own words, or the name of a choice, kept with the message that carries them. Once, also when sent again. */
    fun mine(box: String, text: String, json: JSONObject) = batch {
        val id = stamp(json).getString("id")
        run("DELETE FROM msgs WHERE cid=?", id)
        put(box, waits(json), text, cid = id, wire = json.toString())
        run("UPDATE msgs SET gone=0 WHERE cid=?", id)
    }

    /** An edited answer belongs to a card. It can go again while that card still waits for the same place, as it now stands. */
    fun renewed(wire: String): String? {
        if ("\"rev\"" !in wire) return wire
        val j = JSONObject(wire)
        val t = task(j.optInt("task"))?.takeIf { it.waits } ?: return null
        if (t.json.optString("chat") != j.optString("chat") || j.has("thread") && t.json.optString("thread") != j.optString("thread")) return null
        return j.put("rev", t.json.optInt("rev")).toString()
    }

    /** The message of a failed row, to send again. Null when that is already happening. */
    fun again(row: Long): JSONObject? = batch {
        val (box, text, wire) = rows("SELECT box,text,wire FROM msgs WHERE id=? AND how='fail'", "$row") { Triple(it.getString(0), it.getString(1), it.getString(2)) }.firstOrNull()
            ?.let { (b, t, w) -> Triple(b, t, renewed(w) ?: return@batch null) } ?: return@batch null
        val json = stamp(if (wire.isEmpty()) words(box, text) else JSONObject(wire))
        run("UPDATE msgs SET how=?, why='', at=?, cid=?, wire=?, gone=0 WHERE id=?", waits(json), System.currentTimeMillis(), json.getString("id"), json.toString(), row)
        json
    }

    /**
     * Takes one relay message. Its effect and the fact that it was taken are saved together, so a lost connection or a killed
     * app neither loses nor repeats it. Whatever cannot be read is skipped.
     * `time` is when the relay got it, in its own seconds; `ahead` is how many ms this phone's clock is ahead of the relay's.
     */
    fun receive(key: Key, id: String, body: String, time: Long = System.currentTimeMillis() / 1000, ahead: Long = 0, direct: Boolean = false) {
        val p = runCatching { key.part(Key.TO_PHONE, body) }.getOrNull()
        if (p != null) batch {
            if (rows("SELECT 1 FROM taken WHERE mid=?", p.id) {}.isEmpty()) {
                val now = System.currentTimeMillis()
                run("INSERT OR REPLACE INTO parts VALUES(?,?,?,?)", p.id, p.index, p.data, now)
                val got = rows("SELECT data FROM parts WHERE mid=? ORDER BY n", p.id) { it.getBlob(0) }
                if (got.size == p.count) {
                    run("DELETE FROM parts WHERE mid=?", p.id)
                    run("INSERT INTO taken VALUES(?,?)", p.id, now)
                    runCatching { JSONObject(key.join(got)) }.getOrNull()?.let { take(it, time, ahead) }
                    if (received++ % 50 == 0) tidy(now)
                }
            }
        }
        if (direct) homeLast = id.toLong() else last = id
    }

    private fun take(m: JSONObject, time: Long, ahead: Long) {
        // The relay may have held a sign of life for hours. Its times are whole seconds, so round up, but never into the future.
        val said = minOf(time * 1000 + 999 + ahead, System.currentTimeMillis())
        prefs.edit().putLong("pc_heard", said).apply()
        fun one(item: JSONObject, old: Boolean) {
            if (item.optString("type") == "pong") item.put("time", time).put("at", said)
            note(item, old)
        }
        val items = m.optJSONArray("items").takeIf { m.optString("type") == "batch" } ?: return one(m, false)
        val old = m.optBoolean("old")
        if (old) syncedAt = System.currentTimeMillis()
        val missed = old && prefs.getBoolean("missed", false)
        val known = if (missed) waiting() else listOf()
        since = if (missed) prefs.getLong("missed_since", Long.MAX_VALUE) else Long.MAX_VALUE
        late.clear()
        for (i in 0 until items.length()) items.optJSONObject(i)?.let { one(it, old) }
        if (missed) {
            since = Long.MAX_VALUE
            prefs.edit().remove("missed").apply()
            waiting().filter { it !in known }.take(5).forEach { due("task:${it.first}", Notifier.level(this, task(it.first)!!.json)) }
        }
    }

    /** Something that happened on this phone and may need a notification. */
    fun news(item: JSONObject) = batch { note(item, false) }

    // One odd item must not lose the ones after it.
    private fun note(item: JSONObject, old: Boolean) {
        runCatching { apply(item, old)?.takeIf { !old || late.add(it.optString("chat")) && late.size <= 5 }?.let { due(Notifier.box(it), Notifier.level(this, it)) } }
    }

    /** While a reload fills a gap: Slack messages after this time are news, though they come as old ones. And the chats they are in. */
    private var since = Long.MAX_VALUE
    private val late = mutableSetOf<String>()

    private fun waiting() = tasks().filter { it.waits }.map { it.id to it.json.optInt("rev") }

    private fun due(box: String, channel: String?) {
        val had = due().firstOrNull { it.first == box }?.second
        listOfNotNull(channel, had).minByOrNull(Notifier::rank)?.let { run("INSERT OR REPLACE INTO due VALUES(?,?)", box, it) }
    }

    /** Boxes with news that is not in the shade yet, and how loud. */
    fun due(): List<Pair<String, String>> = rows("SELECT box,channel FROM due") { it.getString(0) to it.getString(1) }
    fun shown(box: String) = run("DELETE FROM due WHERE box=?", box)

    /** After a restart or an update the shade is empty, so what still waits for the owner is put back. */
    fun remind() = batch {
        val day = System.currentTimeMillis() - DAY
        tasks().filter { it.waits && it.at > day }.take(5).forEach { due("task:${it.id}", Notifier.level(this, it.json)) }
        chats().filter { it.unread > 0 && (it.last?.at ?: 0) > day }.take(5).forEach { due("chat:${it.name}", "chat") }
    }

    /** Notes that the link works now. True when it was down so long that the relay, which keeps 12 hours, dropped messages. */
    fun linked(): Boolean {
        val now = System.currentTimeMillis()
        val was = prefs.getLong("linked", now)
        val missed = now - was > 11 * 3_600_000
        prefs.edit().putLong("linked", now).putBoolean("missed", missed || prefs.getBoolean("missed", false)).apply()
        if (missed) prefs.edit().putLong("missed_since", was).apply()
        return missed
    }

    /** Blocking. Asks for everything again; when that fails, the app asks when it is opened. */
    fun reload(missed: Boolean = false) {
        syncAt = System.currentTimeMillis()
        synced(runCatching { send(JSONObject().put("type", "sync")) }.isSuccess)
        // The end of a run may be among what was missed.
        if (missed) runCatching { send(JSONObject().put("type", "sessions")) }
    }

    /** Blocking, and safe to call at any time: sends the changes to the calendar that have not left yet, in the order they were made. */
    fun agendaResend() = agenda.resend()

    /** Keeps what the screens can show and drops the rest. */
    private fun tidy(now: Long) {
        run("DELETE FROM taken WHERE at<?", now - 2 * DAY)
        run("DELETE FROM parts WHERE at<?", now - DAY)
        run("DELETE FROM rooms WHERE at<?", now - 90 * DAY)
        run("DELETE FROM tasks WHERE json LIKE '%\"status\":\"closed\"%' AND id NOT IN (SELECT id FROM tasks ORDER BY id DESC LIMIT 200)")
        run("DELETE FROM threads WHERE auto=0 AND at<?", now - 90 * DAY)
        // Lines of a session's log have no real time; they are fetched again when needed.
        run("DELETE FROM msgs WHERE at<? AND (at>1000 OR substr(box,9) NOT IN (SELECT sid FROM sessions))", now - 90 * DAY)
        rows("SELECT box FROM msgs GROUP BY box HAVING count(*)>400") { it.getString(0) }.forEach {
            run("DELETE FROM msgs WHERE box=?1 AND id NOT IN (SELECT id FROM msgs WHERE box=?1 ORDER BY at DESC, id DESC LIMIT 300)", it)
        }
    }

    /** Applies one item from the computer. Returns what is worth a notification, else null. */
    fun apply(j: JSONObject, old: Boolean = false): JSONObject? = batch { change(j, old) }

    private fun change(j: JSONObject, old: Boolean): JSONObject? {
        val chat = j.optString("chat")
        when (j.optString("type")) {
            "msg" -> {
                val how = j.optString("how")
                val thread = j.optString("thread")
                // A new person falls under the switch for everyone.
                run("INSERT OR IGNORE INTO chats(name,auto) VALUES(?,?)", chat, if (autoAll && j.optBoolean("direct")) 1 else 0)
                j.optString("cid").takeIf { it.isNotEmpty() }?.let { run("DELETE FROM msgs WHERE cid=?", it) }
                val fresh = put("chat:$chat", how, j.optString("text"), j.optLong("at"), j.optLong("mid"))
                // Who wrote what went out under the owner's name. `why` is free there: only a failed message uses it.
                j.optString("by").takeIf { it == "ok" || it == "me" }?.let { run("UPDATE msgs SET why=? WHERE mid=? AND how='me'", it, j.optLong("mid")) }
                // Also for one that came before its thread was known.
                if (thread.isNotEmpty()) run("UPDATE msgs SET thread=? WHERE mid=?", thread, j.optLong("mid"))
                if (j.has("direct")) run("UPDATE chats SET direct=? WHERE name=?", direct(chat, j), chat)
                if (!fresh || old && (how != "in" || j.optLong("at") <= since)) return null
                if (how == "in") {
                    run("UPDATE chats SET unread=unread+1 WHERE name=?", chat)
                    run("UPDATE msgs SET fresh=1 WHERE mid=?", j.optLong("mid"))
                    return j
                }
                read(chat, thread)
                return if (how == "auto") j else null
            }
            "chat" -> run(
                "INSERT INTO chats(name,auto,direct) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET auto=?2, direct=?3",
                chat, if (j.optBoolean("auto")) 1 else 0, direct(chat, j),
            )
            "thread" -> run("INSERT OR REPLACE INTO threads VALUES(?,?,?,?,?)", j.optString("key"), chat, j.optString("title"), if (j.optBoolean("auto")) 1 else 0, j.optLong("at"))
            "pong" -> {
                val now = System.currentTimeMillis()
                val time = j.optLong("time", now / 1000)
                // Compared by the relay's clock alone, whatever the phone's clock did in between.
                if (time >= prefs.getLong("pc_time", 0)) prefs.edit().putLong("pc_time", time).putLong("pc_at", j.optLong("at", now))
                    .putString("pc_version", j.optString("version")).putInt("pc_running", j.optInt("running"))
                    .putInt("pc_left", j.optInt("left")).putBoolean("pc_locked", j.optBoolean("locked")).putString("app", j.optJSONObject("apk")?.toString()).apply()
            }
            // Steps of a run, shown as they happen. Never a notification.
            "events" -> {
                // Left behind while the relay brought the end of that run, they would stand below its answer.
                if (strayed && !near) return null
                val box = j.optInt("task").let { if (it > 0) "task:$it" else "session:" + j.optString("sid") }
                val a = j.getJSONArray("items")
                for (i in 0 until a.length()) a.getJSONObject(i).let { put(box, it.optString("how"), it.optString("text")) }
            }
            "fail" -> {
                val cid = j.optString("cid")
                val (box, wire) = rows("SELECT box,wire FROM msgs WHERE cid=?", cid) { it.getString(0) to it.getString(1) }.firstOrNull() ?: return j
                // One the computer has seen is over, so sending it again makes a new message. One that never left stays itself.
                val lost = j.optBoolean("local")
                val next = if (lost || wire.isEmpty()) wire else JSONObject(wire).apply { remove("id"); remove("at") }.toString()
                run("UPDATE msgs SET how='fail', why=?, wire=?, cid=? WHERE cid=?", j.optString("error"), next, if (lost) cid else null, cid)
                idle(box)
                return j.put("box", box)
            }
            "card" -> {
                val id = j.optInt("task")
                val was = task(id)
                val again = j.remove("again") == true
                val rev = was?.json?.optInt("rev") ?: -1
                if (rev > j.optInt("rev") || was?.json?.toString() == j.toString()) return null
                // A reload does not make an old card new.
                val at = if (old && rev == j.optInt("rev")) was!!.at else System.currentTimeMillis()
                run("INSERT OR REPLACE INTO tasks(id,json,at,seen) VALUES(?,?,?,?)", id, j.toString(), at, 0)
                // The same question in other words: it has rung already.
                if (again && was != null) return JSONObject().put("type", "card").put("task", id).put("again", true)
                return if (old || j.optString("status") == "closed" && !j.optBoolean("mine")) null else j
            }
            // The computer's list wins: anything else was closed while this phone was away.
            "open" -> {
                val a = j.getJSONArray("tasks")
                val ids = (0 until a.length()).map { a.getInt(it) }
                tasks().filter { it.open && it.id !in ids }
                    .forEach { run("UPDATE tasks SET json=? WHERE id=?", JSONObject(it.json.toString()).put("status", "closed").toString(), it.id) }
            }
            "sessions" -> {
                val a = j.getJSONArray("items")
                // A new session whose first prompt did not leave is not known to the computer, and must not vanish here.
                run("DELETE FROM sessions WHERE sid NOT IN (SELECT substr(box,9) FROM msgs WHERE substr(box,1,8)='session:' AND instr(wire,'\"new_session\"')>0 AND (how='fail' OR gone=0 OR gone>?))", System.currentTimeMillis() - 60_000)
                for (i in 0 until a.length()) a.getJSONObject(i).let {
                    addSession(it.optString("sid"), it.optString("name"), it.optString("cwd"), it.optBoolean("live"), it.optBoolean("forked"), it.optBoolean("busy"), i, since(it))
                    room("session:" + it.optString("sid"), it)
                }
                prefs.edit().putString("folders", j.getJSONArray("folders").toString()).putLong("listed", System.currentTimeMillis()).apply()
                syncedAt = System.currentTimeMillis()
            }
            // When the computer could not find out, what it said before stays, with its time.
            "usage" -> prefs.edit().putString("usage", (if ((j.optJSONArray("limits")?.length() ?: 0) > 0) j else JSONObject(prefs.getString("usage", null) ?: "$j").put("note", j.optString("note"))).toString()).putLong("usage_got", System.currentTimeMillis()).apply()
            "context" -> {
                if (j.optString("sid").isNotEmpty()) room("session:" + j.optString("sid"), j)
                if (j.optInt("task") > 0) room("task:" + j.optInt("task"), j)
            }
            "session_log" -> {
                // The end of the conversation as the computer has it. What is here already is matched one to one, newest first.
                val box = "session:" + j.optString("sid")
                val a = j.getJSONArray("lines")
                run("DELETE FROM msgs WHERE box=? AND at<=1000", box)
                val have = messages(box).toMutableList()
                for (i in a.length() - 1 downTo 0) a.getJSONObject(i).let { l ->
                    val (how, text, at) = Triple(l.optString("how"), l.optString("text"), l.optLong("at"))
                    // The computer cuts long ones at 1500.
                    val same = have.indexOfLast { m ->
                        m.how == how && (m.text.trim() == text || text.length >= 1500 && m.text.trim().startsWith(text)) && (at == 0L || Math.abs(m.at - at) < DAY / 2)
                    }
                    if (same >= 0) have.removeAt(same) else put(box, how, text, at = if (at > 0) at else i + 1L)
                }
            }
            "session_busy" -> run("UPDATE sessions SET busy=?, since=? WHERE sid=?", if (j.optBoolean("busy")) 1 else 0, since(j), j.optString("sid"))
            "session_msg" -> {
                val box = "session:" + j.optString("sid")
                put(box, j.optString("how"), j.optString("text"))
                if (j.optString("how") == "claude" && MainActivity.showing != box) run("UPDATE msgs SET fresh=1 WHERE id=(SELECT max(id) FROM msgs WHERE box=?)", box)
                if (!j.optString("text").startsWith("👌")) idle(box)
                return j.put("title", session(j.optString("sid"))?.name ?: "Claude")
            }
            "agenda" -> agenda.take(j)
            "helpers", "memory" -> team.take(j)
            "agenda_fail" -> return agenda.refused(j)
            "due" -> agenda.due(j)
            "settings" -> prefs.edit().putBoolean("full", j.optBoolean("full")).putBoolean("autopilot", j.optBoolean("autopilot")).putBoolean("auto_all", j.optBoolean("auto_all")).apply()
            // It may arrive late, after a newer one.
            "home" -> if (j.optString("url").startsWith("https://") && j.optLong("at") > prefs.getLong("home_at", 0))
                prefs.edit().putString("home", j.getString("url").trimEnd('/')).putLong("home_at", j.getLong("at")).apply()
            "status" -> prefs.edit().putString("status", j.optString("text")).apply()
            "text" -> {
                val task = j.optInt("task")
                put(if (task > 0) "task:$task" else "assistant", "note", j.optString("text"))
                if (task == 0) team.heard(j.optString("text"), j.optString("re"))
                return j
            }
        }
        return null
    }

    private fun room(box: String, j: JSONObject) {
        if (j.optLong("used") > 0 || j.optString("model").isNotEmpty()) run("INSERT OR REPLACE INTO rooms VALUES(?,?,?,?,?)", box, j.optLong("used"), j.optLong("max"), j.optString("model"), System.currentTimeMillis())
    }

    /** By box, for sessions and for tasks that run in one. */
    fun rooms(): Map<String, Room> = rows("SELECT box,used,max,model FROM rooms") { it.getString(0) to Room(it.getLong(1), it.getLong(2), it.getString(3)) }.toMap()

    /** What the computer last said of the Claude plan, null when it never did. */
    val usage: Usage? get() = prefs.getString("usage", null)?.let { s -> runCatching {
        val j = JSONObject(s)
        val a = j.optJSONArray("limits") ?: org.json.JSONArray()
        val got = prefs.getLong("usage_got", 0)
        Usage(minOf(j.optLong("at", got), got), got, (0 until a.length()).map { a.getJSONObject(it) }.map { Limit(it.optString("name"), it.optInt("pct", -1).coerceAtMost(100), it.optLong("resets")) }, j.optString("note"))
    }.getOrNull() }

    /**
     * What became of the owner's last choice on this card. Null when there is none, or when the computer has said something
     * since: then it has decided, and the choices are open again.
     */
    fun tap(t: Task): Tap? {
        val (own, chat) = "task:${t.id}" to "chat:" + t.json.optString("chat")
        val (m, wire, left) = rows("SELECT how,text,at,id,cid,why,gone,wire FROM msgs WHERE box IN (?,?) AND how IN ('me','wait','fail') AND instr(wire,'\"rev\"')>0 ORDER BY at DESC, id DESC LIMIT 5", own, chat) {
            msg(it).let { m -> Triple(m, JSONObject(m.wire), m.left) }
        }.firstOrNull { it.second.optInt("task") == t.id && it.second.optInt("rev") == t.json.optInt("rev") } ?: return null
        val action = wire.optString("action", "send")
        // Several steps of one task may ask in turn, each with buttons of its own. An answer to one is none to the next.
        val buttons = t.json.optJSONArray("buttons")
        val offered = (0 until (buttons?.length() ?: 0)).map { buttons!!.getJSONArray(it).getString(0) }
        if (action !in offered && (offered + action).any { it.startsWith("allow:") || it.startsWith("deny:") }) return null
        if (rows("SELECT 1 FROM msgs WHERE box IN (?,?) AND at>? AND how='note' AND text NOT LIKE '⚙%' LIMIT 1", own, chat, "${m.at}") {}.isNotEmpty()) return null
        val stage = when {
            m.how == "fail" -> Tap.Stage.FAILED
            left == 0L -> Tap.Stage.LEAVING
            System.currentTimeMillis() - left < silence(action) -> Tap.Stage.WAITING
            else -> Tap.Stage.SILENT
        }
        return Tap(action, m.at, left, m.why, stage)
    }

    /** A run that never began, such as in a folder that is not there. Nothing else would end it. */
    private fun idle(box: String) = run("UPDATE sessions SET busy=0 WHERE 'session:'||sid=? AND since=0 AND live=0", box)

    /** When a run began, 0 when not said. It cannot be after this phone heard of it, so a clock that is ahead is cut back. */
    private fun since(j: JSONObject) = if (j.optBoolean("busy")) minOf(j.optLong("since"), System.currentTimeMillis()) else 0

    /**
     * The computer decides from the last day, so someone who was silent looks like a channel to it. Whoever wrote here without
     * a name in front of the text is a person. Same rule as is_direct on the computer.
     */
    private fun direct(chat: String, j: JSONObject): Int {
        if (j.optBoolean("direct")) return 1
        if ('#' in chat || chat.none(Char::isWhitespace) && chat.lowercase() == chat) return 0
        return if (messages("chat:$chat").any { it.how == "in" && !named(it.text) }) 1 else 0
    }

    private fun named(text: String) = text.substringBefore(": ", "").let { it.length in 1..50 && '\n' !in it && (it.startsWith("[") || ' ' in it) }

    private val msg = { c: Cursor -> Msg(c.getString(0), c.getString(1), c.getLong(2), c.getLong(3), c.getString(4) ?: "", c.getString(5), c.getLong(6), c.getString(7) ?: "") }

    fun messages(box: String, limit: Int = 300, thread: String = "") =
        rows("SELECT how,text,at,id,cid,why,gone,wire FROM (SELECT * FROM msgs WHERE box=?1 AND (?2='' OR thread=?2) ORDER BY at DESC, id DESC LIMIT $limit) ORDER BY at, id", box, thread, f = msg)

    /** Newest first; all of them, or the one called `name`. */
    fun chats(name: String = ""): List<Chat> = rows(
        "SELECT m.how, m.text, m.at, m.id, m.cid, m.why, m.gone, m.wire, c.name, c.auto, c.direct, c.unread FROM chats c LEFT JOIN msgs m ON m.id=" +
            "(SELECT id FROM msgs WHERE box='chat:'||c.name ORDER BY at DESC, id DESC LIMIT 1) WHERE ?1='' OR c.name=?1 ORDER BY m.at DESC", name,
    ) { Chat(it.getString(8), it.getInt(9) == 1, it.getInt(10) == 1, it.getInt(11), if (it.isNull(0)) null else msg(it)) }

    private val job = { c: Cursor ->
        val s = c.getString(1)
        Task(c.getInt(0), cards.get(s) ?: JSONObject(s).also { cards.put(s, it) }, c.getLong(2), c.getInt(3) == 1)
    }
    fun tasks(): List<Task> = rows("SELECT id,json,at,seen FROM tasks ORDER BY id DESC LIMIT 200", f = job)
    fun task(id: Int): Task? = rows("SELECT id,json,at,seen FROM tasks WHERE id=?", "$id", f = job).firstOrNull()

    fun addSession(sid: String, name: String, cwd: String, live: Boolean, forked: Boolean, busy: Boolean, pos: Int, since: Long = 0) = batch {
        run("INSERT OR REPLACE INTO sessions(sid,name,cwd,live,forked,busy,pos,since) VALUES(?,?,?,?,?,?,?,?)", sid, name, cwd, if (live) 1 else 0, if (forked) 1 else 0, if (busy) 1 else 0, pos, since)
    }

    fun sessions(sid: String = ""): List<Session> = rows("SELECT sid,name,cwd,live,forked,busy,since,(SELECT count(*) FROM msgs WHERE box='session:'||sid AND fresh=1) FROM sessions WHERE ?1='' OR sid=?1 ORDER BY pos", sid) {
        Session(it.getString(0), it.getString(1), it.getString(2), it.getInt(3) == 1, it.getInt(4) == 1, it.getInt(5) == 1, it.getLong(6), it.getInt(7))
    }
    fun readSession(sid: String) = run("UPDATE msgs SET fresh=0 WHERE box=? AND fresh=1", "session:$sid")
    fun session(sid: String) = sessions(sid).firstOrNull()
    val folders: List<String> get() = org.json.JSONArray(prefs.getString("folders", "[]")).let { a -> (0 until a.length()).map(a::getString) }

    fun threads(chat: String? = null): List<SlackThread> =
        rows("SELECT key,chat,title,auto,at,(SELECT count(*) FROM msgs WHERE thread=key AND fresh=1 AND box='chat:'||chat) FROM threads WHERE ?='' OR chat=? ORDER BY at DESC", chat ?: "", chat ?: "") {
            SlackThread(it.getString(0), it.getString(1), it.getString(2), it.getInt(3) == 1, it.getLong(4), it.getInt(5))
        }
    fun thread(key: String) = threads().firstOrNull { it.key == key }
    val computer get() = Computer(prefs.getLong("pc_at", 0), maxOf(prefs.getLong("pc_at", 0), prefs.getLong("pc_heard", 0)), prefs.getString("pc_version", "")!!, prefs.getInt("pc_running", 0), prefs.getInt("pc_left", -1), prefs.getBoolean("pc_locked", false))

    /** The whole chat, or only one thread of it. */
    fun read(chat: String, thread: String = "") {
        val box = "chat:$chat"
        if (thread.isEmpty()) run("UPDATE chats SET unread=0 WHERE name=? AND unread>0", chat)
        else run("UPDATE chats SET unread=max(0, unread-(SELECT count(*) FROM msgs WHERE box=? AND thread=? AND fresh=1)) WHERE name=? AND unread>0", box, thread, chat)
        run("UPDATE msgs SET fresh=0 WHERE box=?1 AND fresh=1 AND (?2='' OR thread=?2)", box, thread)
    }

    fun newId() = UUID.randomUUID().toString()

    /** Blocking. Throws when the relay did not accept the message. */
    fun send(json: JSONObject) {
        val key = key ?: throw IOException("Chưa ghép máy tính")
        stamp(json)
        val parts = key.seal(Key.TO_PC, json.toString())
        // The computer counts every id once, so one that may have arrived already can go the other way too.
        fun direct() = home.isNotEmpty() && runCatching { URL("$home/${key.topic("home")}/up").let { u -> parts.all { post(u, it, 6_000).first == 200 } } }.getOrDefault(false)
        // Asked once: the link may come back while the relay is busy refusing, and then the straight road was never tried.
        val tried = near
        if (!(tried && direct())) try { relayed(key, parts) } catch (e: IOException) { if (tried || !direct()) throw e }
        batch { run("UPDATE msgs SET gone=? WHERE cid=?", System.currentTimeMillis(), json.getString("id")) }
    }

    private fun relayed(key: Key, parts: List<String>) {
        val url = URL("$relay/${key.topic(Key.TO_PC)}")
        for (part in parts) {
            // Networks often drop one request while switching. The computer counts every id once, so a second try is safe.
            val (code, why) = runCatching { post(url, part) }.getOrElse { Thread.sleep(1000); post(url, part) }
            // 42908 is ntfy's own number for the daily quota. The others pass within minutes.
            if (code == 429) throw IOException(if ("42908" in why) "Hết lượt gửi miễn phí hôm nay" else "Máy trung chuyển đang bận, vài phút nữa bạn gửi lại")
            if (code != 200) throw IOException("Máy trung chuyển báo lỗi $code")
        }
    }

    private fun post(url: URL, body: String, limit: Int = 10_000): Pair<Int, String> {
        val c = url.openConnection() as HttpURLConnection
        try {
            c.requestMethod = "POST"
            c.connectTimeout = limit
            c.readTimeout = limit * 3 / 2
            c.doOutput = true
            c.outputStream.use { it.write(body.toByteArray()) }
            return c.responseCode to (c.errorStream?.bufferedReader()?.use { it.readText() } ?: "")
        } finally {
            // Kept open for the next one, unless something went wrong.
            runCatching { if (c.responseCode == 200) c.inputStream.use { it.readBytes() } else c.disconnect() }.onFailure { c.disconnect() }
        }
    }

    companion object {
        private const val DAY = 86_400_000L
        /** After this long without an answer the owner is told. */
        const val SILENCE = 60_000L
        /** The computer says nothing until a push is over. */
        fun silence(action: String) = if (action == "push") 5 * SILENCE else SILENCE

        /** The message for words said in a box. */
        fun words(box: String, text: String): JSONObject {
            val name = box.substringAfter(':', "")
            val j = JSONObject().put("type", "text").put("text", text)
            return when (box.substringBefore(':')) {
                "chat" -> j.put("type", "send").put("chat", name)
                "session" -> j.put("type", "prompt").put("sid", name)
                "task" -> j.put("task", name.toInt())
                else -> j
            }
        }
        @Volatile private var one: Store? = null
        fun get(c: Context) = one ?: synchronized(this) { one ?: Store(c.applicationContext).also { one = it } }
    }
}
