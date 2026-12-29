package vn.deskdive.phone

import android.database.sqlite.SQLiteDatabase
import android.text.InputFilter
import android.text.InputType
import android.widget.EditText
import android.widget.LinearLayout
import org.json.JSONObject
import java.util.Locale

// The team of assistants and what they remember. The computer keeps both; here is what it last said, and the owner's changes on their way.

internal class Helper(val id: Int, val name: String, val job: String, val on: Boolean, val builtin: Boolean, val open: Int, val done: Int)
internal class Fact(val id: Int, val text: String, val guess: Boolean, val at: Long, val used: Int)
/** What Claude read (`all`, of which `cached` came from the cache) and wrote in so many runs. */
internal class Spent(val runs: Int, val all: Long, val cached: Long, val out: Long)
internal class Spending(val today: Spent, val week: Spent, val kinds: List<Triple<String, Int, Long>>)
internal class Memory(val learning: Boolean, val items: List<Fact>, val use: Spending?)

/** A change the computer has not confirmed. `why` is what it, or the network, said against it. */
internal class Want(val n: Long, val type: String, val id: Int, val json: JSONObject, val left: Long, val why: String) {
    fun stage(now: Long) = when {
        why.isNotEmpty() -> Tap.Stage.FAILED
        left == 0L -> Tap.Stage.LEAVING
        now - left < Store.SILENCE -> Tap.Stage.WAITING
        else -> Tap.Stage.SILENT
    }
    val drop get() = type.endsWith("_drop")
}

class Team internal constructor(private val store: Store) {
    internal companion object {
        const val SINCE = "0.5.0"
        fun create(db: SQLiteDatabase) {
            db.execSQL("CREATE TABLE IF NOT EXISTS lists(type TEXT PRIMARY KEY, json TEXT, got INTEGER)")
            // `top` is the highest id the list had when something new was added to it.
            db.execSQL("CREATE TABLE IF NOT EXISTS wants(n INTEGER PRIMARY KEY AUTOINCREMENT, type TEXT, id INTEGER, json TEXT, top INTEGER, left INTEGER DEFAULT 0, why TEXT DEFAULT '')")
        }
        fun opened(db: SQLiteDatabase) = db.execSQL("UPDATE wants SET why='app bị tắt trước khi gửi xong' WHERE left=0 AND why=''")
        private fun plain(s: String) = s.replace(Regex("\\s+"), " ").trim().lowercase()
        /** The computer may tidy or shorten what it keeps. */
        private fun same(own: String, kept: String) = plain(own) == plain(kept) || plain(kept).trimEnd('…', '.').let { it.length >= 20 && plain(own).startsWith(it) }
        fun group(type: String) = if (type.startsWith("helper")) "helpers" else "memory"
    }

    private fun said(type: String) = store.rows("SELECT json FROM lists WHERE type=?", type) { it.getString(0) }.firstOrNull()?.let { runCatching { JSONObject(it) }.getOrNull() }
    private fun items(j: JSONObject) = j.optJSONArray("items").let { a -> (0 until (a?.length() ?: 0)).mapNotNull { a!!.optJSONObject(it) } }

    /** Null while the computer has never sent them. */
    internal fun helpers(): List<Helper>? = said("helpers")?.let { j ->
        items(j).map { Helper(it.optInt("id"), it.optString("name"), it.optString("job"), it.optBoolean("on"), it.optBoolean("builtin"), it.optInt("open"), it.optInt("done")) }
    }

    internal fun memory(): Memory? = said("memory")?.let { j ->
        fun spent(s: JSONObject?) = Spent(s?.optInt("runs") ?: 0, s?.optLong("in") ?: 0, s?.optLong("cached") ?: 0, s?.optLong("out") ?: 0)
        val use = j.optJSONObject("use")?.let { u ->
            val a = u.optJSONArray("kinds")
            Spending(spent(u.optJSONObject("today")), spent(u.optJSONObject("week")), (0 until (a?.length() ?: 0)).mapNotNull { a!!.optJSONObject(it) }.map { Triple(it.optString("name"), it.optInt("runs"), it.optLong("avg")) })
        }
        Memory(j.optBoolean("learning"), items(j).map { Fact(it.optInt("id"), it.optString("text"), it.optString("how") == "guess", it.optLong("at"), it.optInt("used")) }, use)
    }

    internal fun wants(group: String): List<Want> = store.rows("SELECT n,type,id,json,left,why FROM wants ORDER BY n") { Want(it.getLong(0), it.getString(1), it.getInt(2), JSONObject(it.getString(3)), it.getLong(4), it.getString(5)) }
        .filter { group(it.type) == group }
    internal fun want(n: Long) = (wants("helpers") + wants("memory")).firstOrNull { it.n == n }

    /** Keeps a change before it is sent. The last one about a thing counts; `over` is a failed one that this one replaces. */
    internal fun add(j: JSONObject, over: Long = 0): Want = store.batch {
        val (type, id) = j.getString("type") to j.optInt("id")
        store.run("DELETE FROM wants WHERE n=?", over)
        if (id > 0 || type == "learning") wants(group(type)).filter { it.id == id && (it.type == "learning") == (type == "learning") }.forEach { store.run("DELETE FROM wants WHERE n=?", it.n) }
        val top = said(group(type))?.let(::items)?.maxOfOrNull { it.optInt("id") } ?: 0
        store.run("INSERT INTO wants(type,id,json,top) VALUES(?,?,?,?)", type, id, "$j", top)
        wants(group(type)).last()
    }

    /** To send it again. Something new keeps its number, so the computer cannot count it twice. */
    internal fun again(n: Long): Want? = store.batch {
        want(n)?.let { w ->
            val told = w.left > 0 && w.why.isNotEmpty()
            if (w.id > 0 || told || w.type == "learning") w.json.remove("mid")
            store.run("UPDATE wants SET left=0, why='', json=? WHERE n=?", "${w.json}", n)
            want(n)
        }
    }

    internal fun forget(n: Long) = store.batch { store.run("DELETE FROM wants WHERE n=?", n) }

    /** Blocking. "id" is the message's own number, so the number of the thing goes as "n". */
    internal fun send(w: Want): Throwable? {
        val mid = w.json.optString("mid").ifEmpty { store.newId() }
        store.batch { store.run("UPDATE wants SET json=? WHERE n=?", "${JSONObject("${w.json}").put("mid", mid)}", w.n) }
        val out = JSONObject("${w.json}").apply { remove("mid"); if (has("id")) put("n", w.id) }.put("id", mid)
        return runCatching { store.send(out) }.exceptionOrNull()
            .also { if (it == null) store.batch { store.run("UPDATE wants SET left=? WHERE n=?", System.currentTimeMillis(), w.n) } }
    }

    internal fun failed(n: Long, why: String) = store.batch { store.run("UPDATE wants SET why=? WHERE n=? AND left=0", why, n) }

    /** A list from the computer. What it now shows as done is no longer waited for. */
    internal fun take(j: JSONObject) {
        val type = j.getString("type")
        if (j.optJSONArray("items") == null) return
        store.run("INSERT OR REPLACE INTO lists VALUES(?,?,?)", type, "$j", System.currentTimeMillis())
        val now = items(j)
        val tops = store.rows("SELECT n,top FROM wants") { it.getLong(0) to it.getInt(1) }.toMap()
        for (w in wants(type)) {
            val it = now.firstOrNull { x -> x.optInt("id") == w.id }
            val settled = when (w.type) {
                "helper_drop", "memory_drop" -> it == null
                "memory_keep" -> it == null || it.optString("how") != "guess"
                "learning" -> j.optBoolean("learning") == w.json.optBoolean("on")
                "helper_save" -> now.any { x -> (if (w.id > 0) x === it else x.optInt("id") > (tops[w.n] ?: 0)) &&
                    same(w.json.optString("name"), x.optString("name")) && same(w.json.optString("job"), x.optString("job")) && x.optBoolean("on") == w.json.optBoolean("on") }
                // Told twice, the computer may keep it once.
                else -> now.any { x -> (w.id == 0 || x === it) && same(w.json.optString("text"), x.optString("text")) }
            }
            if (settled) store.run("DELETE FROM wants WHERE n=?", w.n)
        }
    }

    /** The computer says no in plain words. `re` is the message the change went out in; any other text is not about one. */
    internal fun heard(text: String, re: String) {
        if (re.isNotEmpty()) (wants("helpers") + wants("memory")).firstOrNull { it.json.optString("mid") == re }
            ?.let { store.run("UPDATE wants SET why=? WHERE n=?", Pages.flat(Pages.calm(text)), it.n) }
    }
}

/** A thing with a state and what can be done with it: an assistant, something remembered, a switch. `tap` is what a tap on it does. */
internal data class Thing(override val key: String, val title: String, val text: String, val under: String, val state: String = "", val bad: Boolean = false, val on: Boolean? = null,
    val turning: Boolean = false, val dim: Boolean = false, val tap: String = "", val actions: List<Pair<String, String>> = listOf(), val id: Int = 0, val want: Long = 0) : Row
internal data class Bar(val name: String, val value: String, val under: String, val pct: Int)
/** How much was read, as bars with words. `parts` compares kinds of runs. */
internal data class Reading(val times: List<Bar>, val parts: List<Bar>) : Row { override val key get() = "reading" }

/** "850", "126 nghìn", "1,2 triệu" */
internal fun amount(n: Long) = if (n < 1000) "$n" else if (n < 999_500) "${(n + 500) / 1000} nghìn" else "%.1f triệu".format(Locale.ROOT, n / 1e6).replace(".0 ", " ").replace('.', ',')

/** What to show in place of a list the computer has not sent. */
internal fun missing(pc: Computer, asked: Long, now: Long, online: Boolean): Plain {
    val again = listOf(Pages.RELOAD)
    return when {
        pc.at > 0 && older(pc.version, Team.SINCE) -> Plain("Trợ lý trên máy tính đang là bản ${pc.version}, chưa có phần này. Cập nhật lên bản ${Team.SINCE} trên máy tính rồi bấm tải lại. Các việc khác vẫn chạy như cũ.", "Máy tính cần bản mới", again)
        !online -> Plain("Có mạng lại thì bấm tải lại.", "Điện thoại chưa có mạng", again)
        asked == 0L -> Plain("Tin hỏi máy tính chưa gửi đi được.", "Chưa hỏi được máy tính", again)
        now - asked < 40_000 -> Plain("Lần đầu có thể mất nửa phút.", "Đang hỏi máy tính…")
        pc.heard > asked -> Plain("Máy tính có trả lời nhưng không gửi phần này. Trợ lý trên đó có thể cũ hơn bản ${Team.SINCE}, bạn cập nhật rồi bấm tải lại.", "Máy tính cần bản mới", again)
        else -> Plain("Xem máy tính có bật, có mạng và trợ lý đang chạy không, rồi tải lại.", "Máy tính chưa trả lời", again)
    }
}

private fun word(w: Want, now: Long): Pair<String, Boolean> = when (w.stage(now)) {
    Tap.Stage.LEAVING -> (if (w.drop) "Đang xoá, đang gửi tới máy tính…" else "Đang gửi tới máy tính…") to false
    Tap.Stage.WAITING -> (if (w.drop) "Đang xoá, chờ máy tính xác nhận…" else "Chờ máy tính xác nhận…") to false
    Tap.Stage.SILENT -> "Máy tính chưa xác nhận. ${if (w.drop) "Chưa chắc đã xoá." else "Chưa chắc đã lưu."}" to true
    Tap.Stage.FAILED -> (if (w.left > 0) "Máy tính trả lời: ${w.why}" else "Chưa gửi được: ${w.why}. ${if (w.drop) "Chưa xoá." else "Phần bạn nhập vẫn còn đây."}") to true
}

private fun retry(edit: Boolean) = listOfNotNull("again" to "Gửi lại", if (edit) "edit" to "Sửa" else null, "forget" to "Bỏ thay đổi")

internal fun teamRows(all: List<Helper>, wants: List<Want>, now: Long): List<Row> = buildList {
    val new = wants.filter { it.id == 0 }
    if (all.isEmpty() && new.isEmpty()) add(Plain("Bấm Thêm để tạo một trợ lý và nói nó lo việc gì.", "Chưa có trợ lý nào"))
    else add(Plain("Bạn giao việc như bình thường, việc sẽ tới trợ lý hợp với nó. Bấm vào từng trợ lý để sửa."))
    fun thing(key: String, h: Helper, w: Want?): Thing {
        val (state, bad) = w?.let { word(it, now) } ?: ("" to false)
        val save = w?.takeIf { !it.drop }?.json
        val on = if (save != null && !bad) save.optBoolean("on") else h.on
        val count = if (h.id == 0) "" else listOf(if (h.open > 0) "${h.open} việc đang mở" else "", if (h.done > 0) "${h.done} việc đã xong" else "").filter(String::isNotEmpty).joinToString(" · ").ifEmpty { "chưa có việc nào" }
        return Thing(key, save?.optString("name") ?: h.name, save?.optString("job") ?: h.job, listOf(if (on) "Đang bật" else "Đang tắt", count).filter(String::isNotEmpty).joinToString(" · "),
            state, bad, if (h.id == 0) null else on, w != null && !bad, !on, if (h.id == 0 && !bad) "" else "edit", if (bad) retry(!w!!.drop) else listOf(), h.id, w?.n ?: 0)
    }
    all.mapTo(this) { h -> thing("helper:${h.id}", h, wants.lastOrNull { it.id == h.id }) }
    new.mapTo(this) { w -> thing("new:${w.n}", Helper(0, "", "", w.json.optBoolean("on"), false, 0, 0), w) }
}

internal fun memoryRows(m: Memory, wants: List<Want>, whole: Boolean, now: Long, day: (Long) -> String): List<Row> = buildList {
    fun thing(key: String, f: Fact, w: Want?): Thing {
        val (state, bad) = w?.let { word(it, now) } ?: ("" to false)
        val text = w?.takeIf { it.type == "memory_save" }?.json?.optString("text") ?: f.text
        val under = if (f.id == 0) "" else listOf(if (f.at > 0) (if (f.guess) "Rút ra " else "Ghi ") + day(f.at) else "", if (f.used > 0) "đã dùng ${f.used} lần" else "chưa dùng lần nào").filter(String::isNotEmpty).joinToString(" · ")
        val calm = if (f.guess) listOf("keep" to "Đúng rồi", "edit" to "Sửa", "drop" to "Xoá") else listOf("edit" to "Sửa", "drop" to "Xoá")
        return Thing(key, "", text, under, state, bad, turning = w != null && !bad, dim = w?.drop == true, actions = if (bad) retry(w!!.type == "memory_save") else if (w != null) listOf() else calm, id = f.id, want = w?.n ?: 0)
    }
    fun of(f: Fact) = thing("fact:${f.id}", f, wants.lastOrNull { it.id == f.id && it.type != "learning" })
    val (guessed, told) = m.items.partition { it.guess }
    val new = wants.filter { it.type == "memory_save" && it.id == 0 }
    if (guessed.isNotEmpty()) {
        add(Head("Tự rút ra, chờ bạn xem", guessed.size))
        guessed.mapTo(this, ::of)
    }
    add(Head("Bạn đã dặn", told.size + new.size))
    if (told.size + new.size == 0) add(Plain("Chưa có gì. Bấm Thêm để dặn một điều, ví dụ: Trả lời khách thì xưng em, gọi anh chị."))
    new.reversed().mapTo(this) { thing("new:${it.n}", Fact(0, "", false, 0, 0), it) }
    (if (whole) told else told.take(SOME)).mapTo(this, ::of)
    if (told.size > SOME) add(Thing("told", "", "", "", actions = listOf("told" to if (whole) "Thu gọn" else "Xem hết ${told.size} điều")))
    add(Head("Tự học"))
    val w = wants.lastOrNull { it.type == "learning" }
    val (state, bad) = w?.let { word(it, now) } ?: ("" to false)
    add(Thing("learning", "Tự học từ cách bạn làm", "Trợ lý xem bạn sửa, duyệt hay bỏ những gì để rút ra thói quen, rồi hỏi lại bạn ở đây. Dù học được gì, nó cũng không tự gửi hay tự duyệt thay bạn.", "",
        state, bad, if (w != null && !bad) w.json.optBoolean("on") else m.learning, w != null && !bad, tap = "learning", actions = if (bad) retry(false) else listOf(), want = w?.n ?: 0))
    add(Head("Context đã dùng"))
    add(Plain("Context là tất cả những gì Claude phải đọc trước khi trả lời: lời bạn giao, tin nhắn, tệp, những điều đã nhớ. Đọc càng nhiều càng mau hết lượt. Token là đơn vị đếm chữ của Claude."))
    val u = m.use
    if (u == null) add(Plain("Máy tính chưa gửi số nào."))
    else if (u.today.runs == 0 && u.week.runs == 0) add(Plain("7 ngày qua máy tính chưa ghi lần chạy nào."))
    else {
        fun bar(name: String, s: Spent): Bar {
            val pct = if (s.all > 0) (s.cached * 100 / s.all).toInt().coerceIn(0, 100) else 0
            return Bar(name, if (s.runs == 0) "chưa chạy" else "${amount(s.all)} token", if (s.runs == 0) "" else "${s.runs} lần chạy" + (if (s.all > 0) " · $pct% là đọc lại phần đã lưu sẵn, tốn ít hơn đọc mới" else ""), if (s.all > 0) pct else -1)
        }
        val most = u.kinds.maxOfOrNull { it.third } ?: 0
        add(Reading(listOf(bar("Hôm nay", u.today), bar("7 ngày qua", u.week)),
            u.kinds.filter { it.second > 0 }.sortedByDescending { it.third }.map { (name, runs, avg) -> Bar(name, "${amount(avg)} token", "$runs lần", if (most > 0) (avg * 100 / most).toInt() else 0) }))
    }
}

private const val SOME = 8

// ---- the forms ----

/** Typed words are kept under `key` until they are saved, also when the form is left by accident. */
private fun MainActivity.box(key: String, says: String, now: String, most: Int, lines: Int): EditText = field(says, lines).apply {
    inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT or if (lines > 1) InputType.TYPE_TEXT_FLAG_MULTI_LINE else 0
    val s = drafts[key] ?: now
    filters = arrayOf(InputFilter.LengthFilter(maxOf(most, s.length)))
    setText(s); setSelection(length())
    typed { if (it == now) drafts.remove(key) else drafts[key] = it }
}

/** One assistant. `w` is a change of it that did not get through. */
internal fun MainActivity.helperForm(h: Helper?, w: Want?) {
    val key = "helper:${h?.id ?: 0}:"
    val was = w?.json?.takeIf { w.type == "helper_save" }
    val name = box(key + "name", "Tên, ví dụ: Nghiên cứu", was?.optString("name") ?: h?.name ?: "", 40, 1)
    val job = box(key + "job", "Nó lo việc gì, ví dụ: tìm hiểu, so sánh rồi tóm tắt có nguồn", was?.optString("job") ?: h?.job ?: "", 1500, 3)
    val on = toggle().apply { isChecked = was?.optBoolean("on") ?: h?.on ?: true; contentDescription = "Bật trợ lý này" }
    val body = column(name, words("Việc của nó", 13f, R.color.soft, bold = true).apply { pad(0, 12, 0, 4) }, job,
        row().apply { pad(0, 8, 0, 0); minimumHeight = dp(48); addView(words("Bật", 15f), grow()); addView(on); setOnClickListener { on.toggle() } })
    val dirty = drafts.containsKey(key + "name") || drafts.containsKey(key + "job")
    fun clear() { drafts.remove(key + "name"); drafts.remove(key + "job") }
    asked(sheet(if (h == null) "Thêm trợ lý" else "Sửa trợ lý", if (dirty) "Phần bạn gõ dở lần trước vẫn còn đây." else if (h == null) "Nói rõ nó lo việc gì, việc hợp sẽ được giao cho nó." else "", listOfNotNull(
        Choice("Lưu", main = true) {
            val (n, d) = "${name.text}".trim() to "${job.text}".trim()
            if (n.isEmpty() || d.isEmpty()) { toast(if (n.isEmpty()) "Bạn chưa đặt tên cho trợ lý" else "Bạn chưa ghi việc của trợ lý"); helperForm(h, w) }
            else { clear(); change(JSONObject().put("type", "helper_save").put("id", h?.id ?: 0).put("name", n).put("job", d).put("on", on.isChecked), w?.n ?: 0) }
        },
        if (dirty) Choice("Bỏ phần gõ dở") { clear(); helperForm(h, w) } else null,
        if (h != null && !h.builtin) Choice("Xoá trợ lý này", danger = true) {
            asked(sheet("Xoá \"${h.name}\"?", "Việc nó đã làm vẫn còn. Muốn nó nghỉ một thời gian thì chỉ cần tắt.", listOf(Choice("Xoá", danger = true) { clear(); change(JSONObject().put("type", "helper_drop").put("id", h.id)) })))
        } else null,
    ), body))
}

internal fun MainActivity.factForm(f: Fact?, w: Want?) {
    val key = "fact:${f?.id ?: 0}"
    val text = box(key, "Ví dụ: Báo cáo thì viết ngắn, có số liệu trước", w?.json?.optString("text")?.ifEmpty { null } ?: f?.text ?: "", 1000, 3)
    val dirty = drafts.containsKey(key)
    asked(sheet(if (f == null) "Dặn trợ lý một điều" else "Sửa điều này", if (dirty) "Phần bạn gõ dở lần trước vẫn còn đây." else if (f == null) "Trợ lý sẽ nhớ và dùng cho các việc sau." else "", listOfNotNull(
        Choice("Lưu", main = true) {
            val s = "${text.text}".trim()
            if (s.isEmpty()) { toast("Bạn chưa ghi gì"); factForm(f, w) }
            else { drafts.remove(key); change(JSONObject().put("type", "memory_save").put("id", f?.id ?: 0).put("text", s), w?.n ?: 0) }
        },
        if (dirty) Choice("Bỏ phần gõ dở") { drafts.remove(key); factForm(f, w) } else null,
    ), text))
}

/** What a tap on a row of these two screens does. */
internal fun MainActivity.did(t: Thing, what: String) {
    val store = Store.get(this)
    if (what == "told") return unfold("told")
    if (what == "learning") return change(JSONObject().put("type", "learning").put("on", !t.on!!))
    loader.post {
        val w = store.team.want(t.want)
        val h = store.team.helpers()?.firstOrNull { it.id == t.id }
        val f = store.team.memory()?.items?.firstOrNull { it.id == t.id }
        runOnUiThread {
            when (what) {
                "again" -> change(null, t.want)
                "forget" -> loader.post { store.team.forget(t.want) }
                "keep" -> change(JSONObject().put("type", "memory_keep").put("id", t.id))
                "drop" -> asked(sheet("Xoá điều này?", t.text.take(300), listOf(Choice("Xoá", danger = true) { change(JSONObject().put("type", "memory_drop").put("id", t.id)) })))
                "flip" -> if (h != null) change(JSONObject().put("type", "helper_save").put("id", h.id).put("name", t.title).put("job", t.text).put("on", !t.on!!))
                "edit" -> if (place == "team") { if (h != null || w != null) helperForm(h, w) } else if (f != null || w != null) factForm(f, w)
            }
        }
    }
}
