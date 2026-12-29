package vn.deskdive.phone

import android.database.sqlite.SQLiteDatabase
import org.json.JSONArray
import org.json.JSONObject
import java.time.*
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit

private val WALL = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm")
internal fun wall(t: LocalDateTime): String = WALL.format(t)
/** "YYYY-MM-DD HH:MM", or null for anything else. */
internal fun wall(s: String): LocalDateTime? = runCatching { LocalDateTime.parse(s, WALL) }.getOrNull()
internal fun date(s: String): LocalDate? = runCatching { LocalDate.parse(s) }.getOrNull()
internal fun LocalDateTime.ms() = atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
internal fun LocalDate.ms() = atStartOfDay().ms()
internal fun local(ms: Long): LocalDateTime = LocalDateTime.ofInstant(Instant.ofEpochMilli(ms), ZoneId.systemDefault())
private fun JSONArray?.texts() = (0 until (this?.length() ?: 0)).map { this!!.getString(it) }
private fun JSONArray?.numbers() = (0 until (this?.length() ?: 0)).map { this!!.getLong(it) }

/**
 * One appointment or todo, with the owner's changes that the computer has not confirmed.
 * `listed` is the last day the computer worked out the occurrences for; after it this phone does so itself.
 */
class Event(val id: Int, val json: JSONObject, val wait: Wait, private val listed: LocalDate, private val dropped: Set<String> = setOf()) {
    /** Whether a change to it is still here, or has left and was not answered. */
    enum class Wait { NONE, SENT, HERE }

    private fun s(k: String) = json.optString(k)
    val rev get() = json.optInt("rev")
    val todo = s("kind") == "todo"
    val title get() = s("title")
    val place get() = s("place")
    val people get() = s("people")
    val note get() = s("note")
    val start = wall(s("start"))
    val allDay = json.optBoolean("all_day")
    val repeat = s("repeat")
    val until = date(s("until"))
    val remind = json.optJSONArray("remind").numbers().distinct().sortedDescending()
    val set = json.optLong("set")
    private val done = json.optJSONArray("done").texts().toSet()
    private val times = json.optJSONArray("times").numbers().sorted()
    val length = json.optLong("length").coerceAtLeast(0) * MINUTE
    /** How long it takes up the calendar. */
    val span = if (allDay) maxOf(length, DAY) else length

    /** Minutes the computer's wall clock is ahead of this phone's, which may be in another time zone: from 15 hours, as seen from California, to 9 behind. */
    fun shift(t: Long): Long {
        val want = if (allDay) 0 else (start ?: return 0).run { hour * 60 + minute }
        val here = local(t).run { hour * 60 + minute }
        return Math.floorMod(want - here, 1440).let { if (it > 900) it - 1440 else it }.toLong()
    }

    /** The day of an occurrence as the computer names it. */
    fun day(t: Long): LocalDate = local(t).plusMinutes(shift(t)).toLocalDate()
    /** The day it stands under on this phone. A whole day stays that day in every time zone. */
    fun shown(t: Long): LocalDate = if (allDay) day(t) else local(t).toLocalDate()
    /** Its first moment here. */
    fun begins(t: Long) = if (allDay) day(t).ms() else t
    fun ends(t: Long) = begins(t) + span
    fun key(t: Long) = if (start == null) "" else day(t).toString()
    fun isDone(t: Long) = key(t) in done
    /** When the reminder `before` minutes ahead rings. */
    fun fires(t: Long, before: Long) = (if (allDay) day(t).atTime(8, 0).ms() else t) - before * MINUTE

    /** Starts of the occurrences that touch the time from `from` up to `to`. */
    fun starts(from: Long, to: Long): List<Long> {
        val first = start ?: return listOf()
        val known = if (repeat.isEmpty() && times.isEmpty()) listOf(first.ms()) else times
        val more = if (repeat.isEmpty() || local(to).toLocalDate() < listed) listOf() else {
            val shift = times.firstOrNull()?.let(::shift) ?: 0
            days(maxOf(listed, local(from - span).toLocalDate().minusDays(1)).plusDays(1), local(to).toLocalDate().plusDays(1))
                .map { it.atTime(first.toLocalTime()).minusMinutes(shift).ms() }.filter { times.isEmpty() || it > times.last() }
        }
        return (known + more).filter { begins(it) < to && (ends(it) > from || begins(it) >= from) && (dropped.isEmpty() || key(it) !in dropped) }
    }

    /** Days on which it starts, by the same rule as `starts` on the computer: the 31st is the last day of a shorter month. */
    fun days(from: LocalDate, to: LocalDate): List<LocalDate> {
        var first = start!!.toLocalDate()
        while (repeat == "weekdays" && first.dayOfWeek > DayOfWeek.FRIDAY) first = first.plusDays(1)
        val end = if (until != null && until < to) until else to
        val at = maxOf(from, first)
        if (at > end) return listOf()
        fun every(unit: ChronoUnit) = generateSequence(maxOf(0, unit.between(first, at) - 1)) { it + 1 }.map { first.plus(it, unit) }
        val all = when (repeat) {
            "" -> sequenceOf(first)
            "daily", "weekdays" -> generateSequence(at) { it.plusDays(1) }.filter { repeat == "daily" || it.dayOfWeek <= DayOfWeek.FRIDAY }
            "weekly" -> every(ChronoUnit.WEEKS)
            "monthly" -> every(ChronoUnit.MONTHS)
            else -> every(ChronoUnit.YEARS)
        }
        return all.takeWhile { it <= end }.filter { it >= at }.toList()
    }

    companion object {
        const val MINUTE = 60_000L
        const val DAY = 86_400_000L
    }
}

/** A reminder to show now: the occurrence `time`, `before` minutes ahead, due at `at`. `event` is null when only the computer knows it. */
class Bell(val id: Int, val time: Long, val before: Long, val at: Long, val event: Event?, val title: String = "", val text: String = "")

/**
 * The phone's copy of the calendar. The computer decides; what the owner does here shows at once, waits in `agenda_out` and
 * leaves one change per item at a time, so that each one is based on what the computer made of the one before.
 * An item made here has the id -n of its row until the computer has given it one.
 */
class Agenda(private val store: Store) {
    /** Reminders have to be set again. True after a start, whatever happened before it. */
    @Volatile var dirty = true
    /** A change can leave now that could not before. */
    @Volatile var free = false
    private val posting = Any()
    @Volatile private var cache: Pair<Long, List<Event>>? = null

    /** tried: it may have reached the computer. gone: when it left. real: the computer's id for an item that was made here. */
    private class Out(val n: Int, val cid: String, val event: Int, val json: JSONObject, val tried: Boolean, val gone: Long, val real: Int) {
        val type: String get() = json.getString("type")
        val made get() = event == -n
        val whole get() = type == "event_drop" && json.optString("day").isEmpty()
    }

    private fun outs(where: String = "real=0", vararg a: String) = store.rows("SELECT n,cid,event,json,tried,gone,real FROM agenda_out WHERE $where ORDER BY n", *a) {
        Out(it.getInt(0), it.getString(1), it.getInt(2), JSONObject(it.getString(3)), it.getInt(4) == 1, it.getLong(5), it.getInt(6))
    }

    /** Row 0 holds when the computer made the newest list, and a number that grows with every change here. */
    private fun mark() = store.rows("SELECT rev,json FROM agenda WHERE event=0") { it.getLong(0) to it.getString(1).toLong() }.firstOrNull() ?: (0L to 0L)
    private fun changed(at: Long = mark().second) {
        store.run("INSERT OR REPLACE INTO agenda VALUES(0,?,?)", mark().first + 1, "$at")
        cache = null
        dirty = true
    }

    /** How many changes the computer has not confirmed. */
    fun waiting() = outs().size

    /** Everything as the owner should see it. */
    fun items(): List<Event> {
        val (rev, at) = mark()
        cache?.takeIf { it.first == rev }?.let { return it.second }
        val listed = local(at).toLocalDate().plusDays(AHEAD)
        val all = LinkedHashMap<Int, Event>()
        for ((id, j) in store.rows("SELECT event,json FROM agenda WHERE event>0 ORDER BY event") { it.getInt(0) to it.getString(1) })
            runCatching { all[id] = Event(id, JSONObject(j), Event.Wait.NONE, listed) }
        for (o in outs()) runCatching { over(all, o, listed) }
        return all.values.toList().also { cache = rev to it }
    }

    fun event(id: Int) = resolve(id).let { r -> items().firstOrNull { it.id == r } }

    /** The id an item has now. */
    fun resolve(id: Int) = if (id >= 0) id else store.rows("SELECT real FROM agenda_out WHERE n=? AND real>0", "${-id}") { it.getInt(0) }.firstOrNull() ?: id

    /** Lays one unconfirmed change over what the computer said. */
    private fun over(all: MutableMap<Int, Event>, o: Out, listed: LocalDate) {
        val was = all[o.event]
        val wait = if (o.gone == 0L || was?.wait == Event.Wait.HERE) Event.Wait.HERE else Event.Wait.SENT
        val day = o.json.optString("day")
        when (o.type) {
            "event_save" -> {
                val j = JSONObject(was?.json?.toString() ?: "{}")
                val moved = WHEN.any { "${j.opt(it)}" != "${o.json.opt(it)}" }
                FIELDS.forEach { j.put(it, o.json.opt(it)) }
                val (a, b) = wall(j.optString("start")) to wall(j.optString("end"))
                j.put("length", if (a == null || b == null) 0 else ChronoUnit.MINUTES.between(a, b) + if (j.optBoolean("all_day")) 1440 else 0)
                // Only the computer knows which days were taken out, but until it answers the days are worked out here.
                if (moved) j.remove("times")
                all[o.event] = Event(o.event, j, wait, if (j.has("times")) listed else LocalDate.MIN, j.optJSONArray("gone").texts().toSet())
            }
            "event_drop" -> if (day.isEmpty()) all.remove(o.event) else if (was != null) {
                val j = JSONObject(was.json.toString())
                val gone = j.optJSONArray("gone").texts() + day
                all[o.event] = Event(o.event, j.put("gone", JSONArray(gone)), wait, if (j.has("times")) listed else LocalDate.MIN, gone.toSet())
            }
            "event_done" -> if (was != null) {
                val j = JSONObject(was.json.toString())
                val done = j.optJSONArray("done").texts() - day
                all[o.event] = Event(o.event, j.put("done", JSONArray(if (o.json.optBoolean("on")) done + day else done)), wait, if (j.has("times")) listed else LocalDate.MIN, j.optJSONArray("gone").texts().toSet())
            }
        }
    }

    // ---- from the computer ----

    fun take(j: JSONObject) {
        val a = j.getJSONArray("items")
        val items = (0 until a.length()).mapNotNull { a.optJSONObject(it) }.filter { it.optInt("event") > 0 }.associateBy { it.getInt("event") }
        val cid = j.optString("cid")
        val at = j.optLong("at")
        val newest = mark().second
        // A computer whose clock was ahead must not be ignored until its old time comes.
        val now = System.currentTimeMillis()
        val news = at >= newest || newest > now + SNOOZE
        if (news) {
            val old = store.rows("SELECT event,json FROM agenda WHERE event>0") { it.getInt(0) to JSONObject(it.getString(1)).optLong("set") }.toMap()
            store.run("DELETE FROM agenda WHERE event>0")
            items.forEach { (id, i) -> store.run("INSERT INTO agenda VALUES(?,?,?)", id, i.optInt("rev"), i.toString()) }
            for ((id, i) in items) if (old[id].let { it != null && it != i.optLong("set") }) runCatching { again(Event(id, i, Event.Wait.NONE, local(at).toLocalDate().plusDays(AHEAD)), now) }
        }
        val made = items.entries.filter { it.value.optString("made").isNotEmpty() }.associate { it.value.optString("made") to it.key }
        for (o in outs()) {
            if (o.made && o.cid in made) known(o.n, made[o.cid]!!)
            // Also when only the answer to it was lost.
            else if (o.cid == cid || o.tried && news && !o.made && settled(o, items[o.event])) {
                store.run("DELETE FROM agenda_out WHERE n=?", o.n)
                // It is there no more, so nothing further can happen to it.
                if (o.made) store.run("DELETE FROM agenda_out WHERE event=?", o.event)
            } else continue
            // What the owner did next was based on this one.
            val id = if (o.made) made[o.cid] ?: continue else o.event
            val next = outs("real=0 AND event=? AND tried=0", "$id")
            items[id]?.let { i -> next.filter { it.type == "event_save" }.forEach { store.run("UPDATE agenda_out SET json=? WHERE n=?", it.json.put("rev", i.optInt("rev")).toString(), it.n) } }
            if (next.isNotEmpty()) free = true
        }
        store.run("DELETE FROM agenda_out WHERE real>0 AND gone<?", now - 7 * Event.DAY)
        changed(if (news) at else newest)
    }

    /** It has a new time, so what is still ahead rings, even if it was at this time before. */
    private fun again(e: Event, now: Long) {
        for (t in e.starts(now - BACK, now + FAR)) for (b in e.remind) if (e.fires(t, b) > now) store.run("DELETE FROM rung WHERE event=? AND time=? AND before=?", e.id, t, b)
    }

    /** The item that was made here has its real id now. What it rang already stays rung. */
    private fun known(n: Int, id: Int) {
        store.run("UPDATE agenda_out SET real=?, gone=? WHERE n=?", id, System.currentTimeMillis(), n)
        store.run("UPDATE agenda_out SET event=? WHERE event=? AND n<>?", id, -n, n)
        store.run("UPDATE OR REPLACE rung SET event=? WHERE event=?", id, -n)
        store.run("UPDATE OR REPLACE bells SET event=? WHERE event=?", id, -n)
    }

    /** Whether the computer's list already is as this change wants it. */
    private fun settled(o: Out, i: JSONObject?): Boolean {
        val day = o.json.optString("day")
        if (i == null) return o.whole
        return when (o.type) {
            "event_save" -> same(o.json, i)
            "event_done" -> (day in i.optJSONArray("done").texts()) == o.json.optBoolean("on")
            else -> date(day)?.let { d -> Event(o.event, i, Event.Wait.NONE, LocalDate.MAX).run { starts(d.minusDays(1).ms(), d.plusDays(2).ms()).none { key(it) == day } } } == true
        }
    }

    private fun same(a: JSONObject, b: JSONObject) = FIELDS.all { "${a.opt(it)}" == "${b.opt(it)}" }

    /** A change that the computer did not make. The item goes back to how it is there, and the owner is told why. */
    fun refused(j: JSONObject): JSONObject? {
        val o = outs("real=0 AND cid=?", j.optString("cid")).firstOrNull() ?: return null
        val title = items().firstOrNull { it.id == o.event }?.title ?: o.json.optString("title").ifEmpty { base(o.event)?.optString("title") ?: "" }
        store.run("DELETE FROM agenda_out WHERE n=?", o.n)
        if (o.made) store.run("DELETE FROM agenda_out WHERE event=?", o.event)
        changed()
        if (outs("real=0 AND event=?", "${o.event}").isNotEmpty()) free = true
        val what = when (o.type) { "event_save" -> if (o.made) "Chưa thêm được vào lịch" else "Chưa sửa được lịch"; "event_drop" -> "Chưa xoá được lịch"; else -> "Chưa đánh dấu được việc" }
        val text = "⚠️ $what \"${Pages.flat(title).take(120)}\": ${j.optString("error").ifEmpty { "không rõ lý do" }}"
        store.put("assistant", "note", text)
        return JSONObject().put("type", "text").put("text", text)
    }

    private fun base(id: Int) = store.rows("SELECT json FROM agenda WHERE event=?", "$id") { JSONObject(it.getString(0)) }.firstOrNull()

    // ---- from the owner ----

    /** Keeps a change made here. Changes that never left are folded together, so the computer hears only the result. Returns the item's id. */
    fun change(j: JSONObject): Int = store.batch {
        var id = resolve(j.optInt("event"))
        val mine = outs("real=0 AND event=?", "$id")
        // One made here that is no more. Saved again it is a new one.
        if (id < 0 && mine.none { it.made }) { if (j.getString("type") == "event_save") id = 0 else return@batch id }
        val here = mine.filter { !it.tried }
        val old = items().firstOrNull { it.id == id }
        fun put(event: Int) {
            store.run("INSERT INTO agenda_out(cid,event,json) VALUES(?,?,?)", store.newId(), event, j.put("event", event).toString())
        }
        var now = id
        when (j.getString("type")) {
            "event_save" -> {
                val last = here.lastOrNull { it.type == "event_save" }
                when {
                    old != null && same(j, old.json) -> Unit
                    last != null -> store.run("UPDATE agenda_out SET json=? WHERE n=?", j.put("event", last.json.optInt("event")).put("rev", last.json.optInt("rev")).toString(), last.n)
                    else -> {
                        put(id)
                        if (id == 0) {
                            now = -store.rows("SELECT max(n) FROM agenda_out") { it.getInt(0) }.first()
                            store.run("UPDATE agenda_out SET event=? WHERE n=?", now, -now)
                        }
                    }
                }
            }
            "event_drop" -> if (j.optString("day").isNotEmpty()) put(id) else {
                here.forEach { store.run("DELETE FROM agenda_out WHERE n=?", it.n) }
                if (here.none { it.made } && (id < 0 || base(id) != null)) put(id)
            }
            else -> {
                here.filter { it.type == "event_done" && it.json.optString("day") == j.optString("day") }.forEach { store.run("DELETE FROM agenda_out WHERE n=?", it.n) }
                put(id)
            }
        }
        changed()
        // The owner knows what they set just now, so a moment that is over does not ring.
        if (j.getString("type") == "event_save") items().firstOrNull { it.id == now }?.let { e ->
            val t = System.currentTimeMillis()
            if (old != null && WHEN.any { "${j.opt(it)}" != "${old.json.opt(it)}" }) again(e, t)
            for (s in e.starts(t - BACK, t + FAR)) for (b in e.remind) if (e.fires(s, b) <= t) rang(Bell(now, s, b, 0, e))
        }
        now
    }

    /** One change per item is on its way at a time. One without an answer goes again after a minute; the computer counts it once. */
    fun resend(): Unit = synchronized(posting) {
        free = false
        while (true) {
            val (o, j) = store.batch {
                val now = System.currentTimeMillis()
                val o = outs().distinctBy { it.event }.firstOrNull { it.gone == 0L || now - it.gone !in 0..60_000 } ?: return@batch null
                // Kept as it goes out, so that a second try is the same message.
                if (!o.json.has("at")) o.json.put("at", now - store.ahead)
                val j = o.json.put("id", o.cid).put("event", maxOf(o.event, 0))
                store.run("UPDATE agenda_out SET tried=1, json=? WHERE n=?", j.toString(), o.n)
                o to j
            } ?: return
            if (runCatching { store.send(j) }.isFailure) return
            store.batch { store.run("UPDATE agenda_out SET gone=? WHERE n=? AND real=0", System.currentTimeMillis(), o.n); changed() }
        }
    }

    // ---- reminders ----

    /** The computer's second try at a reminder. It rings with the others, unless that one rang. */
    fun due(j: JSONObject) {
        val before = j.optLong("before").coerceAtLeast(0)
        store.run("INSERT OR REPLACE INTO bells VALUES(?,?,?,?,?,?)", j.getInt("event"), j.getLong("time"), before, System.currentTimeMillis(), j.optString("title"), j.optString("text"))
        dirty = true
    }

    /** Rings again in ten minutes. */
    fun later(id: Int, time: Long) = store.batch {
        store.run("INSERT OR REPLACE INTO bells VALUES(?,?,?,?,'','')", resolve(id), time, AGAIN, System.currentTimeMillis() + SNOOZE)
        dirty = true
    }

    private fun rung(id: Int, time: Long, before: Long) = store.rows("SELECT 1 FROM rung WHERE event=? AND time=? AND before=?", "$id", "$time", "$before") {}.isNotEmpty()

    fun rang(b: Bell) {
        if (b.before == AGAIN) store.run("DELETE FROM bells WHERE event=? AND time=? AND before=? AND at<=?", b.id, b.time, b.before, b.at)
        else {
            store.run("INSERT OR IGNORE INTO rung VALUES(?,?,?)", b.id, b.time, b.before)
            store.run("DELETE FROM bells WHERE event=? AND time=? AND before=?", b.id, b.time, b.before)
        }
    }

    /** Worth saying at all: not over yet, or only just. */
    private fun useful(e: Event, t: Long, at: Long, now: Long) = now - at < LATE || now < maxOf(e.ends(t), e.begins(t))

    /** What has to ring now, and what is only to be noted as rung because a later one of the same appointment says it all. */
    fun ringing(now: Long): Pair<List<Bell>, List<Bell>> {
        val all = mutableListOf<Bell>()
        val gone = mutableListOf<Bell>()
        val items = items()
        val rung = store.rows("SELECT event,time,before FROM rung") { Triple(it.getInt(0), it.getLong(1), it.getLong(2)) }.toSet()
        for (e in items) if (e.start != null && e.remind.isNotEmpty()) for (t in e.starts(now - BACK, now + (e.remind.first() + 1440) * Event.MINUTE)) {
            if (e.isDone(t)) continue
            for (b in e.remind) e.fires(t, b).let { at -> if (at in e.set..now && useful(e, t, at, now) && Triple(e.id, t, b) !in rung) all += Bell(e.id, t, b, at, e) }
        }
        val by = items.associateBy { it.id }
        for (b in store.rows("SELECT event,time,before,at,title,text FROM bells") { Bell(it.getInt(0), it.getLong(1), it.getLong(2), it.getLong(3), by[it.getInt(0)], it.getString(4), it.getString(5)) }) {
            val e = b.event
            val there = e != null && b.time in e.starts(b.time - Event.DAY, b.time + Event.DAY) && !e.isDone(b.time)
            val at = if (b.before == AGAIN) b.at else e?.fires(b.time, b.before) ?: (b.time - b.before * Event.MINUTE)
            // The clock was set back: ten minutes stay ten minutes.
            if (b.before == AGAIN && there && b.at > now) { if (b.at > now + SNOOZE) store.run("UPDATE bells SET at=? WHERE event=? AND time=? AND before=?", now + SNOOZE, b.id, b.time, b.before) }
            else if (b.before == AGAIN) { if (there && useful(e!!, b.time, at, now)) all += b else gone += b }
            // One this phone does not know yet rings on the computer's word, unless the owner just deleted it here.
            else if (Triple(b.id, b.time, b.before) in rung || now - at >= LATE || !(there || e == null && base(b.id) == null)) gone += b
            else if (all.none { it.id == b.id && it.time == b.time && it.before == b.before }) all += Bell(b.id, b.time, b.before, at, e, b.title, b.text)
        }
        val last = all.groupBy { it.id to it.time }.values.map { g -> g.maxBy { it.at } }
        return last.sortedBy { it.time } to all - last.toSet() + gone
    }

    /** The next moment something rings; at the latest in a month, when the days have to be worked out anew. */
    fun next(now: Long): Long? {
        val snoozed = store.rows("SELECT min(at) FROM bells WHERE before=$AGAIN AND at>?", "$now") { it.getLong(0) }.firstOrNull()?.takeIf { it > 0 }
        val with = items().filter { it.start != null && it.remind.isNotEmpty() }
        val own = with.mapNotNull { e ->
            e.starts(now - BACK, now + FAR + (e.remind.first() + 1440) * Event.MINUTE).filterNot(e::isDone).flatMap { t -> e.remind.map { e.fires(t, it) } }.filter { it > now && it >= e.set }.minOrNull()
        }.minOrNull()
        return listOfNotNull(snoozed, own, (now + FAR).takeIf { with.isNotEmpty() }).minOrNull()
    }

    fun tidy(now: Long) { store.run("DELETE FROM rung WHERE time<?", now - 90 * Event.DAY); store.run("DELETE FROM bells WHERE before<>$AGAIN AND at<?", now - Event.DAY) }

    companion object {
        /** Stands for "ring again" where the minutes before the start are. */
        const val AGAIN = -1L
        const val SNOOZE = 10 * Event.MINUTE
        /** After this long a reminder is of no use, unless its appointment is still ahead or going on. */
        const val LATE = 120 * Event.MINUTE
        private const val BACK = 2 * Event.DAY
        private const val FAR = 30 * Event.DAY
        /** How many days ahead the computer lists the occurrences. */
        private const val AHEAD = 60L
        private val WHEN = listOf("start", "all_day", "repeat", "until")
        private val FIELDS = listOf("kind", "title", "place", "people", "note", "end", "remind") + WHEN

        fun create(db: SQLiteDatabase) {
            db.execSQL("CREATE TABLE IF NOT EXISTS agenda(event INTEGER PRIMARY KEY, rev INTEGER, json TEXT)")
            // Numbers are never used twice: a notification may still carry an old one.
            db.execSQL("CREATE TABLE IF NOT EXISTS agenda_out(n INTEGER PRIMARY KEY AUTOINCREMENT, cid TEXT UNIQUE, event INTEGER, json TEXT, tried INTEGER DEFAULT 0, gone INTEGER DEFAULT 0, real INTEGER DEFAULT 0)")
            db.execSQL("CREATE TABLE IF NOT EXISTS rung(event INTEGER, time INTEGER, before INTEGER, PRIMARY KEY(event, time, before))")
            db.execSQL("CREATE TABLE IF NOT EXISTS bells(event INTEGER, time INTEGER, before INTEGER, at INTEGER, title TEXT, text TEXT, PRIMARY KEY(event, time, before))")
        }

        /** Why this cannot be saved, or "", and what the owner should know before saving. */
        fun check(j: JSONObject, now: LocalDateTime): Pair<String, String> {
            val (a, b) = wall(j.optString("start")) to wall(j.optString("end"))
            val all = j.optBoolean("all_day")
            val until = date(j.optString("until"))
            val repeat = j.optString("repeat").isNotEmpty()
            val wrong = when {
                j.optString("title").isBlank() -> "Bạn chưa ghi tên."
                a == null && j.optString("kind") != "todo" -> "Lịch hẹn cần có ngày."
                a != null && b != null && b < a -> if (all) "Ngày kết thúc đang trước ngày bắt đầu." else "Giờ kết thúc đang trước giờ bắt đầu."
                a != null && repeat && until != null && until < a.toLocalDate() -> "Ngày thôi lặp đang trước ngày bắt đầu."
                else -> ""
            }
            val over = a != null && (if (all) (b ?: a).toLocalDate() < now.toLocalDate() else a < now) && (!repeat || until != null && until < now.toLocalDate())
            return wrong to if (over) "Lúc này đã qua, nên sẽ không nhắc. Bạn vẫn lưu được." else ""
        }

        /** The appointments that share time with another one, as id and start. Whole days and todos take no time from others. */
        fun clashes(all: List<Pair<Event, Long>>): Map<Pair<Int, Long>, List<Pair<Event, Long>>> {
            val out = HashMap<Pair<Int, Long>, MutableList<Pair<Event, Long>>>()
            val open = mutableListOf<Pair<Event, Long>>()
            for (x in all.filter { (e, _) -> !e.todo && !e.allDay && e.span > 0 }.sortedBy { it.second }) {
                open.removeAll { (e, t) -> e.ends(t) <= x.second }
                for (y in open) if (y.first.id != x.first.id) {
                    out.getOrPut(x.first.id to x.second) { mutableListOf() } += y
                    out.getOrPut(y.first.id to y.second) { mutableListOf() } += x
                }
                open += x
            }
            return out
        }
    }
}
