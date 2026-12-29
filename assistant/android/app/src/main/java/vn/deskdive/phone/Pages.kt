package vn.deskdive.phone

import org.json.JSONObject
import java.text.SimpleDateFormat
import java.time.LocalDate
import java.time.YearMonth
import java.util.*
import java.util.concurrent.ConcurrentHashMap

/** One row of a list. Rows are plain values, so a new list can be compared with the one on screen. */
internal sealed interface Row { val key: String }
internal data class Head(val text: String, val count: Int = 0) : Row { override val key get() = "head:$text" }
internal data class Plain(val text: String, val title: String = "", val actions: List<String> = listOf()) : Row { override val key get() = "plain" + title }
internal enum class Tone { ACCENT, GOOD, SOFT, ALERT }
internal data class Item(override val key: String, val open: String, val title: String, val under: String, val time: String, val tone: Tone,
    val dim: Boolean = false, val badge: Int = 0, val tag: String = "", val task: Int = 0, val moving: Boolean = false, val alert: Boolean = false) : Row
internal data class Switching(val flip: Flip, val title: String, val under: String) : Row { override val key get() = "flip:${flip.id}" }
internal data class Mine(override val key: String, val text: String, val note: String, val failed: Boolean,
    val act: String = "", val id: Long = 0, val cid: String = "") : Row
internal data class Said(override val key: String, val block: Block, val raw: String, val first: Boolean, val tone: Tone, val label: String) : Row
internal data class Note(override val key: String, val text: String, val alert: Boolean) : Row
internal data class Step(override val key: String, val name: String, val arg: String, val whole: Boolean) : Row
internal data class Fold(override val key: String, val count: Int, val open: Boolean) : Row
internal data class Live(val text: String, val since: Long, val stop: String) : Row { override val key get() = "live" }
internal data class Part(val label: String, val text: String)
/** A task's content. `out` is the exact text that would leave the computer. `ask` shows the choices.
 * `moved`: it changed while it was being read; `held`: just now, so a finger on its way must not hit it.
 * `file` goes along with `out`; `trouble` is why the last try failed. `sent` takes the choices away, `word` says what became of the last one. */
internal data class Card(val id: Int, val rev: Int, val heading: String, val title: String, val parts: List<Part>, val out: Part?,
    val buttons: List<Pair<String, String>>, val ask: Boolean, val sent: Boolean, val chat: Boolean, val to: String, val moved: Boolean, val held: Boolean,
    val file: String = "", val trouble: String = "", val word: String = "", val bad: Boolean = false, val helper: String = "") : Row { override val key get() = "card:$id" }

/** The day being looked at, and the month under it when that is open. */
internal data class Days(val label: String, val day: LocalDate, val chosen: Boolean, val month: YearMonth?, val counts: Map<LocalDate, Int>, val today: LocalDate) : Row { override val key get() = "days" }
/** One occurrence in the calendar. `mark` is what is special about it, `bad` when that is a clash. */
internal data class Slot(override val key: String, val id: Int, val time: Long, val from: String, val to: String, val title: String, val mark: String, val bad: Boolean,
    val under: String, val todo: Boolean, val done: Boolean, val dim: Boolean, val late: Boolean) : Row
internal data class Facts(val id: Int, val time: Long, val title: String, val state: String, val bad: Boolean, val parts: List<Part>, val todo: Boolean, val done: Boolean, val again: Boolean) : Row { override val key get() = "facts:$id:$time" }

/** A switch kept by the computer. `on` is what the computer last said, `turning` what was asked and not confirmed yet. */
internal data class Flip(val type: String, val arg: String, val name: String, val on: Boolean, val turning: Boolean?, val warning: String, val late: Boolean = false) {
    val id get() = "$type:$arg"
    val state get() = if (late) "chờ máy tính…" else when (turning) { true -> "đang bật…"; false -> "đang tắt…"; null -> if (on) "bật" else "tắt" }
    fun json(on: Boolean): JSONObject = JSONObject().put("type", type).put("on", on).apply {
        if (type == "auto") put("chat", arg) else if (type == "auto_thread") put("key", arg)
    }
}

internal class Page(
    val place: String, val title: String, val under: String, val tone: Tone, val rows: List<Row>,
    val flips: List<Flip> = listOf(), val hint: String = "", val notice: String = "",
    val end: Boolean = false, val watch: JSONObject? = null, val stick: Boolean = false, val halves: List<String> = listOf(),
    val badges: List<Int> = listOf(), val asks: Boolean = false,
    /** The channel a thread is part of. */
    val whole: String = "",
    /** The context of the Claude session behind it. */
    val room: Room? = null,
    /** Something new can be added here. */
    val adds: Boolean = false,
)

/** `at`: when `rev` replaced another one on screen; `newAt`: when the words to decide on did. */
internal data class Seen(val rev: Int, val words: String, val at: Long, val newAt: Long)

/** What the screens know that the store does not. Written on the main thread, read by the loader. */
internal class Known {
    val asked = ConcurrentHashMap<String, Pair<Boolean, Long>>() // switches waiting for the computer
    val tapped = ConcurrentHashMap<Int, Triple<Int, Long, String>>() // task -> rev, time and name of a choice that is not in the store yet
    val stopping = ConcurrentHashMap<String, Long>() // sessions told to stop
    val open: MutableSet<String> = ConcurrentHashMap.newKeySet() // unfolded steps
    val halves = ConcurrentHashMap<String, Int>()
    val cancelled: MutableSet<String> = ConcurrentHashMap.newKeySet() // waiting messages being taken back
    val shown = ConcurrentHashMap<Int, Seen>() // task -> what is on screen of it
    @Volatile var day: LocalDate? = null // the day chosen in the calendar, null for what is coming
    @Volatile var form: Pair<JSONObject, String>? = null // the appointment being written, and how it was before
    @Volatile var month: YearMonth? = null // the month that is open there
    @Volatile var muted = false // the phone does not let the app notify
    @Volatile var pingAt = 0L
    @Volatile var offAt = 0L // since when the phone has no connection, 0 when it has
    val listsAt = ConcurrentHashMap<String, Long>() // when the team or the memory was last asked for
    @Volatile var usageAt = 0L // when the use of the plan was last asked for
    @Volatile var limitedAt = 0L // when the relay last refused for the day
}

/** Turns what is stored into what is shown. Runs on the loader thread only. */
internal class Pages(private val store: Store, private val md: Markdown, private val known: Known) {
    private val clock = SimpleDateFormat("HH:mm", Locale.ROOT)
    private val date = SimpleDateFormat("dd/MM", Locale.ROOT)
    private var now = 0L

    fun page(place: String): Page {
        now = System.currentTimeMillis()
        known.offAt = if (store.online) 0 else if (known.offAt == 0L) now else known.offAt
        return when {
            place.startsWith("chat:") -> chat(place.drop(5))
            place.startsWith("thread:") -> thread(place.drop(7))
            place.startsWith("task:") -> task(place.drop(5).toIntOrNull() ?: 0)
            place.startsWith("session:") -> session(place.drop(8))
            place.startsWith("event:") -> event(Spot.of(place))
            place == "assistant" -> assistant()
            place == "team" -> team()
            place == "memory" -> memory()
            place == "tab1" -> slack()
            place == "tab2" -> claude()
            place == "tab3" -> agenda()
            else -> home()
        }
    }

    // ---- tabs ----

    private fun tab(n: Int, title: String, rows: List<Row>, flips: List<Flip> = listOf()): Page {
        val (line, tone) = computer()
        return Page("tab$n", title, line, tone, rows, flips, if (n == 3) "mai 3h chiều họp với khách" else "Giao việc cho trợ lý", notice(),
            badges = listOf(store.tasks().count(::needs), store.chats().count { it.unread > 0 }, store.sessions().count { it.unread > 0 }, left()))
    }

    /** Only what the computer itself said counts as a sign of life. */
    private fun computer(): Pair<String, Tone> {
        val pc = store.computer
        val waiting = known.pingAt > pc.heard
        return when {
            !store.online -> "Điện thoại đang nối lại…" to Tone.SOFT
            waiting && now - known.pingAt < 20_000 -> "Đang hỏi máy tính…" to Tone.SOFT
            waiting && pc.heard == 0L -> "Máy tính chưa trả lời lần nào" to Tone.ALERT
            waiting -> "Máy tính không trả lời · lần cuối ${ago(pc.heard)}" to Tone.ALERT
            pc.heard == 0L -> "Chưa hỏi máy tính" to Tone.SOFT
            now - pc.heard < 6 * 60_000 -> if (pc.locked && now - pc.at < 30 * 60_000) "Máy tính đang khoá · trả lời ${ago(pc.at)}" to Tone.ACCENT else "Máy tính trả lời lúc ${ago(pc.heard)}" to Tone.GOOD
            else -> "Nghe máy tính lần cuối ${ago(pc.heard)}${if (pc.locked) " · lúc đó đang khoá" else ""}" to Tone.SOFT
        }
    }

    /** `since` is when the oldest thing here began to wait for the computer, 0 when nothing does, -1 on a tab. */
    private fun notice(since: Long = -1): String {
        val pc = store.computer
        val inside = since >= 0
        return when {
            known.limitedAt > 0 && date.format(known.limitedAt) == date.format(now) -> "Hết lượt gửi miễn phí hôm nay. Tin gửi từ đây chưa tới được máy tính."
            inside && known.offAt > 0 && now - known.offAt > 8000 -> "Điện thoại chưa có mạng. Bạn vẫn đọc được tin cũ."
            !store.near && pc.left in 0..20 && date.format(pc.at) == date.format(now) -> "Máy tính chỉ còn ${pc.left} lượt gửi hôm nay, tin về có thể thiếu."
            since > 0 && known.pingAt > pc.heard && now - known.pingAt >= 20_000 -> "Máy tính không trả lời" + (if (pc.heard > 0) " từ ${ago(pc.heard)}" else "") + ". $LATE"
            since > 0 && pc.locked && now - pc.at < 30 * 60_000 -> "Máy tính đang khoá (lúc ${ago(pc.at)}). Tin Slack và thao tác màn hình chờ tới khi mở khoá."
            store.syncAt > store.syncedAt && now - store.syncAt < 30_000 -> LOADING
            store.syncAt > 0 && store.syncedAt >= store.syncAt && now - store.syncedAt < 20_000 -> "$LOADED ${clock.format(store.syncedAt)}."
            known.asked.values.any { now - it.second > GIVE_UP } -> "Máy tính không trả lời lệnh bật tắt lúc ${ago(known.asked.values.maxOf { it.second })}. Công tắc đang hiện trạng thái cũ."
            store.syncAt > store.syncedAt && now - store.syncAt >= 30_000 -> "Máy tính chưa trả lời lần tải lại lúc ${ago(store.syncAt)}."
            else -> ""
        }
    }

    private fun needs(t: Task) = t.waits && t.json.optString("kind") != "fyi"

    /** What the owner is told about the last choice: whether the choices are gone, the words, and whether something is wrong. */
    private class Word(val sent: Boolean, val short: String, val long: String, val bad: Boolean, val close: Boolean)

    private fun word(t: Task): Word? {
        val tap = store.tap(t)
        val fresh = known.tapped[t.id]?.takeIf { it.first == t.json.optInt("rev") && it.second > (tap?.at ?: 0) && now - it.second < 10_000 }
        val action = fresh?.third ?: tap?.action ?: return null
        val close = action == "close"
        return when (if (fresh != null) Tap.Stage.LEAVING else tap!!.stage) {
            Tap.Stage.LEAVING -> Word(true, "Đang chuyển lựa chọn", if (known.offAt > 0) "Điện thoại chưa có mạng, đang thử chuyển, chờ máy tính nhận…" else LEAVING, false, close)
            Tap.Stage.WAITING -> Word(true, "Đã gửi lựa chọn", if (action == "push") "Đã gửi lựa chọn, chờ máy tính push xong…" else "Đã gửi lựa chọn, chờ máy tính làm…", false, close)
            Tap.Stage.SILENT -> Word(false, "Máy tính chưa trả lời", UNHEARD, true, close)
            Tap.Stage.FAILED -> Word(false, "Lựa chọn chưa tới máy tính", "Lựa chọn vừa rồi chưa làm được: ${tap!!.why.ifEmpty { "không rõ lý do" }}. Bấm lại để thử lần nữa.", true, close)
        }
    }

    /** What the computer said of a VS Code session is only true for a while; it does not follow those. */
    private fun busy(x: Session) = x.busy && (x.since > 0 || !x.live || now - store.listedAt < 5 * 60_000)

    private fun item(t: Task): Item {
        val j = t.json
        val who = if (j.optBoolean("mine")) "Bạn giao" else j.optString("from")
        val word = if (t.open) word(t) else null
        val bad = t.open && (word?.bad ?: failed(t))
        return Item("task:${t.id}", "task:${t.id}", j.optString("title").ifEmpty { "Đang xem tin…" },
            (word?.short ?: if (bad) "Chưa gửi được" else if (t.open) calm(j.optString("heading")) else "Đã xong") + j.optString("helper").let { if (it.isEmpty()) "" else " · $it" } + " · " + who, ago(t.at),
            if (bad) Tone.ALERT else if (word?.sent == true || t.open && j.optString("heading").startsWith("📨")) Tone.ACCENT else if (!t.open || t.waits && !needs(t)) Tone.SOFT else if (t.waits) Tone.ACCENT else Tone.GOOD,
            dim = !t.open, task = if (t.open) t.id else 0, moving = t.open && !t.waits || word?.sent == true, alert = bad)
    }

    private fun item(x: Session, rooms: Map<String, Room>): Item {
        val pct = rooms["session:${x.sid}"]?.pct ?: -1
        return Item("session:${x.sid}", "session:${x.sid}", x.name.ifEmpty { "Phiên chưa đặt tên" },
            "${x.folder} · ${if (busy(x)) "đang chạy" else if (x.busy) "đang chạy lúc ${ago(store.listedAt)}" else "đang rảnh"}", "", if (x.unread > 0) Tone.ACCENT else if (busy(x)) Tone.GOOD else Tone.SOFT, badge = x.unread,
            tag = if (pct >= 0) "ngữ cảnh $pct%" else "", moving = busy(x), alert = pct >= FULL_AT)
    }

    private fun home(): Page {
        val all = store.tasks()
        val (needs, rest) = all.filter { it.open }.partition(::needs)
        val (told, busy) = rest.partition { it.waits }
        val running = store.sessions().filter(::busy)
        val done = all.filter { !it.open }.take(20)
        val last = store.messages("assistant").lastOrNull()
        val rooms = store.rooms()
        val rows = buildList {
            if (known.muted) add(Plain("Có việc cần bạn quyết thì app không báo được.", "Thông báo đang tắt", listOf(NOTIFY)))
            if (all.isEmpty() && last == null && running.isEmpty()) {
                add(first("Chưa có việc nào", "Nhắn việc bạn muốn làm vào ô bên dưới. Ai nhờ gì trên Slack cũng hiện ở đây.",
                    listOf("Tìm hiểu giúp tôi nên mua máy in nào cho văn phòng", "Viết email xin lỗi khách vì giao hàng trễ", "Nhắc tôi 3h chiều gọi lại cho khách", "Tìm file hợp đồng mới nhất trong máy")))
                addAll(ways())
                return@buildList
            }
            if (last != null) {
                add(Item("assistant", "assistant", "Trò chuyện với trợ lý", (if (last.how == "note") "" else "Bạn: ") + flat(calm(last.text)), ago(last.at), Tone.SOFT))
            }
            add(Head("Cần bạn quyết", needs.size))
            if (needs.isEmpty()) add(Plain("Không có gì cần bạn quyết."))
            // The most urgent first; the rest stay in their order.
            needs.sortedByDescending { it.json.optInt("priority", 1) }.mapTo(this, ::item)
            // Whatever does not wait for the owner stays out of the way until asked for.
            val open = "others" in known.open
            val counts = listOf(busy.size + running.size to "đang làm", told.size to "để biết", done.size to "đã xong").filter { it.first > 0 }
            if (counts.isNotEmpty()) add(Plain(counts.joinToString(" · ") { "${it.first} ${it.second}" }, "Việc khác", listOf(if (open) LESS else OTHERS)))
            if (open) {
                if (busy.size + running.size > 0) add(Head("Đang làm", busy.size + running.size))
                busy.mapTo(this, ::item)
                running.mapTo(this) { item(it, rooms) }
                if (told.isNotEmpty()) add(Head("Để biết", told.size))
                told.mapTo(this, ::item)
                if (done.isNotEmpty()) add(Head("Đã xong"))
                done.mapTo(this, ::item)
            }
            add(Head("Trợ lý"))
            addAll(ways())
        }
        return tab(0, "DeskDive", rows, listOf(
            flip("full", "", "Giao 100%", store.full,
                "Ai nhắn riêng hoặc nhắc tên bạn thì trợ lý tự lo hết bằng tên bạn: trả lời, kiểm tra, sửa code, hỏi BA hoặc SID, push nhánh riêng, tạo PR, ghi Jira. Bạn chỉ duyệt code. Merge, deploy và ghi database vẫn hỏi bạn."),
            flip("autopilot", "", "Tự sửa code", store.autopilot,
                "Ai nhờ sửa lỗi thì trợ lý tự sửa trên nhánh riêng trong máy bạn rồi báo kết quả, không chờ bạn duyệt kế hoạch. Đẩy code lên server vẫn chờ bạn bấm."),
            flip("auto_all", "", "Tự trả lời chat riêng", store.autoAll, ALL)))
    }

    /** The way to the team and the memory. */
    private fun ways(): List<Row> {
        val old = store.computer.let { it.at > 0 && older(it.version, Team.SINCE) }
        val none = if (old) "Cần bản mới trên máy tính" else "Máy tính chưa gửi"
        val all = store.team.helpers()
        val facts = store.team.memory()?.items
        val guessed = facts?.count { it.guess } ?: 0
        return listOf(
            Item("team", "team", "Đội trợ lý", all?.let { h -> "${h.count { it.on }} đang bật" + h.sumOf { it.open }.let { if (it > 0) " · $it việc đang mở" else "" } } ?: none, "", Tone.SOFT),
            Item("memory", "memory", "Trí nhớ", facts?.let { if (it.isEmpty()) "Chưa nhớ điều gì" else "${it.size - guessed} điều bạn dặn" } ?: none, "", if (guessed > 0) Tone.ACCENT else Tone.SOFT, tag = if (guessed > 0) "$guessed chờ bạn xem" else ""))
    }

    private fun team() = store.team.helpers().let { all ->
        val rows = all?.let { teamRows(it, store.team.wants("helpers"), now) } ?: listOf(missing(store.computer, known.listsAt["helpers"] ?: 0, now, store.online))
        Page("team", "Đội trợ lý", all?.let { h -> "${h.count { it.on }}/${h.size} đang bật" } ?: "", Tone.SOFT, rows, notice = notice(0), adds = all != null)
    }

    private fun memory() = store.team.memory().let { m ->
        val rows = m?.let { memoryRows(it, store.team.wants("memory"), "told" in known.open, now, date::format) } ?: listOf(missing(store.computer, known.listsAt["memory"] ?: 0, now, store.online))
        Page("memory", "Trí nhớ", if (m == null) "" else "${m.items.size} điều đang nhớ", Tone.SOFT, rows, notice = notice(0), adds = m != null)
    }

    /** Nothing to show yet: say whether that is because nothing came, or because the computer has not answered. */
    private fun first(title: String, text: String, actions: List<String> = listOf()): Plain {
        val quiet = store.syncAt > maxOf(store.computer.at, store.syncedAt)
        return when {
            quiet && now - store.syncAt < 30_000 -> Plain("Lần đầu có thể mất nửa phút.", "Đang lấy dữ liệu từ máy tính…")
            quiet -> Plain("Nếu chờ mãi không có, xem máy tính có bật, có mạng và trợ lý đang chạy (deskdive-assistant start) không, rồi tải lại.", "Chưa nhận được gì từ máy tính", listOf(RELOAD))
            else -> Plain(text, title, actions)
        }
    }

    private fun slack(): Page {
        val threads = store.threads()
        val by = threads.groupBy { it.chat }
        val chats = store.chats().let { c -> c + (by.keys - c.map { it.name }.toSet()).map { Chat(it, auto = false, direct = false, unread = 0, last = null) } }
        val on = threads.filter { it.auto }
        val rows = buildList {
            if (chats.isEmpty()) add(first("Chưa có tin Slack", "Tin mới tới máy tính sẽ hiện ở đây."))
            if (on.isNotEmpty()) add(Head("Thread đang tự trả lời", on.size))
            on.mapTo(this) { thread(it, it.chat) }
            if (on.isNotEmpty()) add(Head("Tất cả"))
            chats.mapTo(this) { c ->
                val mine = c.last?.how in MINE
                val auto = by[c.name].orEmpty().count { it.auto }
                Item("chat:${c.name}", "chat:${c.name}", c.name, (if (mine) "Bạn: " else "") + flat(c.last?.text ?: "${by[c.name]?.size ?: 0} thread"),
                    c.last?.let { ago(it.at) } ?: "", if (c.unread > 0) Tone.ACCENT else Tone.SOFT, badge = c.unread,
                    tag = if (c.auto) "tự trả lời" else if (auto > 0) "$auto thread tự trả lời" else "")
            }
        }
        return tab(1, "Slack", rows, listOf(flip("auto_all", "", "Tự trả lời mọi chat riêng", store.autoAll, ALL)))
    }

    private fun claude(): Page {
        val (live, mine) = store.sessions().partition { it.live }
        val rooms = store.rooms()
        return tab(2, "Claude", buildList {
            if (live.isNotEmpty()) add(Head("Đang mở trên máy tính", live.size))
            live.mapTo(this) { item(it, rooms) }
            if (mine.isNotEmpty()) add(Head("Mở từ điện thoại", mine.size))
            mine.mapTo(this) { item(it, rooms) }
            if (isEmpty()) add(Plain("Bấm Phiên mới để cho Claude chạy trong một thư mục trên máy tính.", "Chưa thấy phiên nào", listOf(RELOAD)))
        })
    }

    // ---- the calendar ----

    private class Time(val e: Event, val t: Long) {
        val begins = e.begins(t)
        val ends = e.ends(t)
        val done get() = e.isDone(t)
        val pair get() = e to t
    }

    /** Occurrences that touch these days, in their order. */
    private fun times(from: LocalDate, to: LocalDate) = store.agenda.items().flatMap { e -> e.starts(from.ms(), to.plusDays(1).ms()).map { Time(e, it) } }
        .sortedWith(compareBy({ it.begins }, { !it.e.allDay }, { it.ends }, { it.e.id }))

    /** Todos whose day is over. One that repeats comes again anyway. */
    private fun overdue(today: LocalDate) = store.agenda.items().filter { it.todo && it.repeat.isEmpty() && it.start != null }
        .flatMap { e -> e.starts(0, today.ms()).map { Time(e, it) } }.filter { !it.done && it.ends <= today.ms() && it.begins < today.ms() }.sortedBy { it.begins }

    /** What today still holds. */
    private fun left(): Int {
        val today = local(now).toLocalDate()
        return times(today, today).count { !it.done && (it.e.todo || maxOf(it.ends, it.begins + 1) > now) } + overdue(today).size
    }

    private fun slot(x: Time, group: String, clashes: Map<Pair<Int, Long>, List<Pair<Event, Long>>>): Slot {
        val (e, t) = x.pair
        val timed = e.start != null && !e.allDay
        val on = !e.todo && timed && now >= t && now < x.ends
        val clash = clashes[e.id to t].orEmpty()
        val late = group == "late"
        val day = e.shown(t)
        // One that began on an earlier day than the one it stands under says so.
        val since = timed && group != "late" && group != "" && "$day" != group
        return Slot("slot:$group:${e.id}:$t", e.id, t,
            if (e.start == null) "" else if (late || since) short(day) else if (e.allDay) "cả ngày" else clock(t),
            if (!timed) "" else if (late || since) clock(t) + if (since) " →" else "" else if (e.span > 0) clock(x.ends) else "",
            flat(e.title), listOf(if (on) "đang diễn ra" else "", if (clash.isNotEmpty()) "trùng giờ" else "", when (e.wait) { Event.Wait.HERE -> "chưa gửi"; Event.Wait.SENT -> "chờ máy tính"; else -> "" })
                .filter(String::isNotEmpty).joinToString(" · "), clash.isNotEmpty(),
            listOf(if (e.allDay && e.span > Event.DAY) "tới hết ${short(day.plusDays(e.span / Event.DAY - 1))}" else "", flat(e.place), if (e.people.isBlank()) "" else "với ${flat(e.people)}", repeats(e)).filter(String::isNotEmpty).joinToString(" · "),
            e.todo, x.done, x.done || !e.todo && maxOf(x.ends, x.begins + 1) <= now, late)
    }

    private fun agenda(): Page {
        val today = local(now).toLocalDate()
        val items = store.agenda.items()
        val chosen = known.day
        val month = known.month
        val waiting = store.agenda.waiting()
        val rows = buildList {
            val counts = month?.let { m -> HashMap<LocalDate, Int>().also { c ->
                val (a, b) = m.atDay(1).minusDays(7) to m.atEndOfMonth().plusDays(7)
                for (e in items) for (t in e.starts(a.ms(), b.plusDays(1).ms())) {
                    var d = maxOf(e.shown(t), a)
                    do { c.merge(d, 1, Int::plus); d = d.plusDays(1) } while (d <= b && d.ms() < e.ends(t))
                }
            } }.orEmpty()
            val day = chosen ?: today
            add(Days(if (near(day, today) == named(day, today)) named(day, today) else "${near(day, today)}, ${named(day, today).replaceFirstChar(Char::lowercase)}", day, chosen != null, month, counts, today))
            if (known.muted) add(Plain("Tới giờ hẹn thì app không báo được.", "Thông báo đang tắt", listOf(NOTIFY)))
            if (waiting > 0) add(Note("waiting", if (store.online) "$waiting thay đổi đang chờ máy tính xác nhận." else "$waiting thay đổi chưa gửi tới máy tính. Có mạng là tự gửi.", false))
            if (chosen != null) {
                val all = times(chosen, chosen)
                val clash = Agenda.clashes(all.map { it.pair })
                if (all.isEmpty()) add(Plain("Bấm Thêm để ghi lịch vào ngày này.", "Không có lịch"))
                all.mapTo(this) { slot(it, "$chosen", clash) }
                return@buildList
            }
            if (items.isEmpty()) {
                add(first("Chưa có lịch nào", "Bấm Thêm, hoặc nhắn cho trợ lý ở ô bên dưới như nhắn một người. Tới giờ điện thoại tự nhắc, kể cả khi máy tính tắt.",
                    listOf("mai 3h chiều họp với khách", "thứ 6 nhắc tôi gửi báo cáo tuần")))
                return@buildList
            }
            // The whole list is what the computer sends: two months. Later days are found by choosing them.
            val all = times(today, today.plusDays(60)) + items.filter { it.start != null && it.repeat.isEmpty() }.flatMap { e -> e.starts(today.plusDays(61).ms(), Long.MAX_VALUE / 2).filter { e.begins(it) >= today.plusDays(61).ms() }.map { Time(e, it) } }.sortedBy { it.begins }
            val clash = Agenda.clashes(all.map { it.pair })
            val far = today.plusDays(NEAR)
            val days = all.groupBy { maxOf(it.e.shown(it.t), today) }
            add(Head("Hôm nay"))
            days[today].orEmpty().let { d ->
                if (d.isEmpty()) add(Plain("Hôm nay không có lịch."))
                d.mapTo(this) { slot(it, "$today", clash) }
            }
            val late = overdue(today)
            if (late.isNotEmpty()) add(Head("Chưa làm, đã qua ngày", late.size))
            late.mapTo(this) { slot(it, "late", mapOf()) }
            val (done, open) = items.filter { it.start == null }.map { Time(it, 0) }.partition { it.done }
            if (open.size + done.size > 0) add(Head("Chưa hẹn giờ", open.size))
            open.mapTo(this) { slot(it, "", clash) }
            done.takeLast(5).reversed().mapTo(this) { slot(it, "", clash) }
            var hidden = false
            for ((d, x) in days.toSortedMap()) {
                if (d <= today) continue
                // What comes every day would bury the rest.
                val shown = if (d < far) x else x.filter { it.e.repeat !in OFTEN }
                hidden = hidden || shown.size < x.size
                if (shown.isEmpty()) continue
                add(Head(near(d, today)))
                shown.mapTo(this) { slot(it, "$d", clash) }
            }
            if (hidden) add(Note("often", "Lịch lặp hằng ngày, hằng tuần chỉ hiện tới ${short(far.minusDays(1))}. Muốn xem xa hơn thì chọn ngày ở trên.", false))
        }
        return tab(3, "Lịch", rows)
    }

    private fun event(s: Spot): Page {
        val place = "event:${s.id}:${s.time}"
        val e = store.agenda.event(s.id)
        // A card of the past, or a day that was taken out of a repeated one.
        if (e == null || e.start != null && s.time !in e.starts(s.time - Event.DAY, s.time + Event.DAY) && e.repeat.isNotEmpty())
            return Page(place, "Lịch", "", Tone.SOFT, listOf(Plain("Lịch này đã bị xoá hoặc dời sang lúc khác. Xem ở tab Lịch.", "Không còn ở đây")))
        // After a move a single one is simply shown at its new time.
        val t = if (e.repeat.isEmpty() && e.start != null) e.starts(0, Long.MAX_VALUE / 2).firstOrNull() ?: s.time else s.time
        val x = Time(e, t)
        val today = local(now).toLocalDate()
        val with = if (e.start == null) listOf() else Agenda.clashes(times(e.shown(t), local(x.ends).toLocalDate()).map { it.pair })[e.id to t].orEmpty()
        val on = !e.todo && e.start != null && !e.allDay && now >= t && now < x.ends
        val parts = listOf(
            Part("Lúc", if (e.start == null) "Chưa hẹn giờ" else "${near(e.shown(t), today).let { if (it == named(e.shown(t), today)) it else "$it, ${named(e.shown(t), today).replaceFirstChar(Char::lowercase)}" }}\n${hours(e, t)}" +
                if (e.shift(t) != 0L) "\nGiờ trên máy tính: ${wall(local(t).plusMinutes(e.shift(t))).drop(11)}" else ""),
            Part("Trùng giờ với", with.joinToString("\n") { (o, at) -> "${flat(o.title)} (${hours(o, at)})" }),
            Part("Lặp lại", if (e.repeat.isEmpty()) "" else repeats(e).replaceFirstChar(Char::uppercase) + (e.until?.let { ", tới hết ${short(it)}/${it.year}" } ?: "")),
            Part("Nhắc", if (e.start == null) "" else if (e.remind.isEmpty()) "Không nhắc" else e.remind.joinToString(", ", transform = ::before).replaceFirstChar(Char::uppercase) + if (e.allDay) " (tính từ 08:00)" else ""),
            Part("Ở đâu", e.place.trim()), Part("Với ai", e.people.trim()), Part("Ghi chú", e.note.trim()),
        ).filter { it.text.isNotEmpty() }
        val state = when (e.wait) {
            Event.Wait.HERE -> "Chưa gửi tới máy tính, có mạng là tự gửi. Điện thoại vẫn nhắc đúng giờ."
            Event.Wait.SENT -> "Đã gửi, chờ máy tính xác nhận."
            else -> if (x.done) "Đã xong" else if (on) "Đang diễn ra" else ""
        }
        return Page(place, if (e.todo) "Việc cần làm" else "Lịch hẹn", if (e.start == null) "Chưa hẹn giờ" else "${near(e.shown(t), today)} · ${hours(e, t)}", Tone.SOFT,
            listOf(Facts(e.id, t, e.title, state, false, parts, e.todo, x.done, e.repeat.isNotEmpty())))
    }

    // ---- conversations ----

    private fun chat(name: String): Page {
        val c = store.chats(name).firstOrNull()
        val threads = store.threads(name)
        val direct = c?.direct == true
        val half = if (direct) 1 else known.halves[name] ?: (if (threads.isEmpty() || c != null && c.unread > 0) 1 else 0).also { known.halves[name] = it }
        // Only what is on screen counts as read.
        if (half == 1 && MainActivity.showing == "chat:$name") store.read(name)
        val msgs = store.messages("chat:$name")
        val waits = msgs.firstOrNull { it.how == "wait" }?.at ?: 0
        val asks = asks(waits)
        if (c != null && direct) {
            val draft = store.tasks().firstOrNull { it.waits && it.json.optString("chat") == name && buttons(it).any { b -> b.first == "send" } }
            // While it is typed into Slack there is nothing to choose, but the owner must see that it goes on.
            val going = if (draft != null) null else store.tasks().firstOrNull { it.status == "fixing" && it.json.optString("kind") == "reply" && it.json.optString("chat") == name }
            val rows = talk(msgs, name, false) + listOfNotNull(draft?.let { card(it, true) }, going?.let { Live(calm(it.json.optString("heading")), began(it), "") })
            return Page("chat:$name", name, "Chat riêng", Tone.SOFT, rows.ifEmpty { listOf(Plain("Chưa có tin nào.")) },
                listOf(flip("auto", name, "Tự trả lời", c.auto, what("chat này"))), "Nhắn cho $name", notice(waits), stick = true, asks = asks)
        }
        val rows = if (half == 0) threads.map { thread(it, "") }.ifEmpty { listOf(Plain("Thread có người tag bạn sẽ hiện ở đây.", "Chưa có thread nào")) }
            else talk(msgs, name, false).ifEmpty { listOf(Plain("Chưa có tin nào.")) }
        return Page("chat:$name", name, if (half == 0) "Bật thread nào thì chỉ thread đó được tự trả lời" else "Kênh, nhóm chỉ xem. Muốn trả lời thì mở việc của thread.",
            Tone.SOFT, rows, if (c?.auto == true) listOf(flip("auto", name, "Tự trả lời", true, "")) else listOf(), notice = notice(waits), stick = half == 1, asks = asks,
            halves = listOf("Thread · ${threads.size}", "Tin nhắn · ${msgs.size}" + if (half == 0 && (c?.unread ?: 0) > 0) " (${c!!.unread} mới)" else ""))
    }

    /** When the oldest thing said here, and not answered yet, was said. 0 when nothing waits. */
    private fun waits(msgs: List<Msg>) = (msgs.firstOrNull { it.how == "wait" } ?: msgs.lastOrNull()?.takeIf { it.how == "me" && it.at > 1000 })?.at ?: 0

    /** Worth asking whether the computer is there. */
    private fun asks(since: Long) = since > 0 && now - since > 30_000 && store.computer.heard < since

    private fun thread(t: SlackThread, where: String) = flip("auto_thread", t.key, "Tự trả lời thread này", t.auto, what("thread này")).let {
        Switching(it, flat(t.title).ifEmpty { "Thread không có chữ" }, listOf(where, if (t.unread > 0) "${t.unread} tin mới" else "", "tự trả lời: ${it.state}", ago(t.at)).filter(String::isNotEmpty).joinToString(" · "))
    }

    private fun thread(key: String): Page {
        val t = store.thread(key) ?: return Page("thread:$key", "Thread", "", Tone.SOFT, listOf(Plain("Máy tính chưa gửi thread này.", "", listOf(RELOAD))), notice = notice(0))
        if (MainActivity.showing == "thread:$key") store.read(t.chat, key)
        val rows = talk(store.messages("chat:${t.chat}", thread = key), t.chat, false)
        // An answer is agreed to in its task, which shows all of it.
        val tasks = store.tasks().filter { it.open && it.json.optString("thread") == key }.map(::item)
        return Page("thread:$key", flat(t.title).ifEmpty { "Thread không có chữ" }, t.chat, Tone.SOFT,
            (if (tasks.isEmpty()) rows else rows + Head("Việc của thread này") + tasks).ifEmpty { listOf(Plain("Tin cũ có thể chưa ghi thuộc thread nào. Bấm Cả kênh để xem mọi tin.", "Chưa có tin nào của thread này")) },
            listOf(flip("auto_thread", key, "Tự trả lời thread này", t.auto, what("thread này"))), notice = notice(0), stick = true, whole = t.chat)
    }

    private fun task(id: Int): Page {
        val t = store.task(id) ?: return Page("task:$id", "Việc #$id", "", Tone.SOFT, listOf(Plain("Máy tính chưa gửi nội dung việc này.", "", listOf(RELOAD))), notice = notice(0))
        val j = t.json
        val running = t.open && !t.waits
        val card = card(t, false)
        val msgs = store.messages("task:$id")
        val said = talk(msgs, "", running)
        val waits = waits(msgs)
        val word = word(t)
        val rows = if (t.waits) said + card else listOf(card) + said + listOfNotNull(
            if (word?.bad == true && t.open) Note("tap", word.long, true) else null,
            if (running) Live(if (word?.sent == true && word.close) "Đang dừng" else calm(j.optString("heading")).ifEmpty { "Đang làm" }, began(t), if (word?.sent == true) "" else "Dừng") else null)
        val thread = j.optString("thread").takeIf { it.isNotEmpty() }?.let(store::thread)
        val chat = j.optString("chat").takeIf { it.isNotEmpty() && thread == null }?.let { n -> store.chats(n).firstOrNull { it.direct } }
        return Page("task:$id", if (j.optBoolean("mine")) "Bạn giao" else j.optString("from"),
            listOf("Việc #$id", j.optString("channel").takeIf { it != "phone" && it != j.optString("from") }.orEmpty(), if (t.open) "" else "đã xong").filter(String::isNotEmpty).joinToString(" · "),
            Tone.SOFT, rows,
            listOfNotNull(thread?.let { flip("auto_thread", it.key, "Tự trả lời thread này", it.auto, what("thread này")) },
                chat?.let { flip("auto", it.name, "Tự trả lời ${it.name}", it.auto, what("chat này")) }),
            if (t.open) "Nhắn thêm về việc này" else "Nhắn để làm tiếp việc này", notice(waits), end = t.open && word?.sent != true, stick = true, asks = asks(waits),
            room = store.rooms()["task:$id"],
            watch = if (running) JSONObject().put("type", "watch").put("task", id) else null)
    }

    /** By the computer's clock when it said so, but never later than this phone heard of it. */
    private fun began(t: Task) = t.json.optLong("since").let { if (it > 0) minOf(it, t.at) else t.at }

    private fun session(sid: String): Page {
        val x = store.session(sid)
        if (MainActivity.showing == "session:$sid" && (x?.unread ?: 0) > 0) store.readSession(sid)
        val msgs = store.messages("session:$sid")
        // A line of its log may be the owner's own words from the computer; only what was sent from here can wait.
        val waits = waits(msgs.filterNot { it.how == "me" && it.wire.isEmpty() })
        val busy = x != null && busy(x)
        val asked = msgs.lastOrNull { it.how == "me" && it.at > 1000 }
        // One that runs in VS Code and was never prompted from here cannot be stopped from here.
        val ours = x != null && (!x.live || x.forked || asked != null)
        val rows = buildList {
            if (x?.live == true) add(Note("live-note", "Phiên này đang mở trong VS Code. Tin từ đây chạy trên bản nối tiếp cùng ngữ cảnh, không hiện trong tab đó.", false))
            if (msgs.isEmpty()) add(Plain("Đã hỏi máy tính đoạn gần nhất. Bạn nhắn luôn cũng được."))
            addAll(talk(msgs, "", busy, days = true))
            // Asked to stop, and not heard of since.
            val stopping = known.stopping[sid]?.let { at -> now - at < Store.SILENCE && msgs.none { it.how == "note" && it.at > at } } == true
            if (busy && stopping) add(Live("Đang dừng", 0, ""))
            else if (busy && !x!!.live && x.since == 0L) add(Live("Chờ máy tính nhận", 0, "Dừng"))
            else if (busy) add(Live("Đang làm", if (x!!.since > 0) x.since else if (ours) asked?.at ?: 0 else 0, if (ours) "Dừng" else ""))
        }
        return Page("session:$sid", x?.name?.ifEmpty { null } ?: "Phiên Claude", x?.cwd ?: "", Tone.SOFT, rows, hint = "Nhắn cho Claude", notice = notice(waits), stick = true, asks = asks(waits),
            room = store.rooms()["session:$sid"], watch = if (busy && ours) JSONObject().put("type", "watch").put("sid", sid) else null)
    }

    private fun assistant(): Page {
        val msgs = store.messages("assistant")
        val mine = store.tasks().filter { it.json.optBoolean("mine") }.sortedBy { it.at }.toMutableList()
        // Tasks sit in the conversation at the time they last changed.
        val rows = buildList {
            var from = 0
            for (t in mine) {
                val to = msgs.indexOfFirst { it.at > t.at }.let { if (it < 0) msgs.size else it }.coerceAtLeast(from)
                addAll(talk(msgs.subList(from, to), "", false))
                add(item(t))
                from = to
            }
            addAll(talk(msgs.subList(from, msgs.size), "", false))
        }.distinctBy { it.key }
        return Page("assistant", "Trợ lý", if (store.status.isEmpty()) "Bạn đang rảnh" else "Bạn: ${store.status}", Tone.SOFT,
            rows.ifEmpty { listOf(first("Giao việc cho trợ lý", "Nhắn như nhắn một người.", listOf("Tóm tắt hôm nay có gì", "Tôi đang họp tới 4h"))) },
            hint = "Giao việc cho trợ lý", notice = notice(waits(msgs)), stick = true, asks = asks(waits(msgs)))
    }

    /** `who` is the other person of a Slack chat, empty when Claude or the assistant is talking. */
    private fun talk(all: List<Msg>, who: String, running: Boolean, days: Boolean = who.isNotEmpty()): List<Row> = buildList {
        val msgs = all.filterIndexed { i, m ->
            when (m.how) {
                // The last step's words that came back as the answer.
                "claude" -> all.drop(i + 1).firstOrNull { it.how != "tool" }?.let { it.how == "claude" && it.text == m.text } != true
                else -> true
            }
        }
        val seen = HashMap<Long, Int>()
        var i = 0
        var day = ""
        while (i < msgs.size) {
            val m = msgs[i]
            val key = "m${m.at}-${seen.merge(m.at, 1, Int::plus)}"
            if (m.at > 1000) date.format(m.at).let { d ->
                if (days && d != day) add(Head(if (d == date.format(now)) "Hôm nay" else d))
                day = d
            }
            if (isStep(m)) {
                var end = i
                while (end < msgs.size && isStep(msgs[end])) end++
                steps(key, msgs.subList(i, end), running && end == msgs.size)
                i = end
                continue
            }
            i++
            val time = if (m.at > 1000) clock.format(m.at) else ""
            val failed = m.how == "fail"
            when {
                // A choice belongs to the card it was made on, so it is never offered again by itself.
                m.how in MINE && (m.text.startsWith(PICK) || who.isEmpty() && m.text in PICKS) -> m.text.removePrefix(PICK).let {
                    add(Note(key, if (failed) "Chưa gửi được: $it. Lý do: ${why(m)}" else "Bạn chọn: $it", failed))
                }
                m.how in MINE -> {
                    val back = m.cid in known.cancelled
                    val taken = failed && Notifier.CANCELLED in m.why
                    add(Mine(key, m.text, listOf(when {
                        m.how == "auto" -> "Trợ lý tự trả lời"; m.how == "wait" -> if (back) "Đang huỷ…" else "Chờ máy tính gửi"
                        taken -> "Bạn đã huỷ, chưa gửi"; failed -> "Chưa gửi được, ${why(m)}"; m.left == 0L -> "Đang gửi…"
                        m === msgs.last() && m.wire.isNotEmpty() && now - m.at > Store.SILENCE && store.computer.heard < m.at -> "Máy tính chưa trả lời"
                        m.how == "me" && m.why == "ok" -> "Trợ lý soạn, bạn duyệt"; m.how == "me" && m.why == "me" -> "Bạn viết"
                        else -> ""
                    }, time).filter(String::isNotEmpty).joinToString(" · "), failed && !taken, if (failed) (if (store.renewed(m.wire) != null) "Gửi lại" else "") else if (m.how == "wait" && !back) CANCEL else "", m.id, m.cid))
                }
                else -> {
                    val theirs = m.how == "in"
                    val text = if (theirs) m.text else calm(m.text)
                    (if (theirs) md.plain(text) else md.blocks(text)).forEachIndexed { n, b ->
                        add(Said("$key.$n", b, text, n == 0, if (m.text.startsWith("⚠")) Tone.ALERT else Tone.ACCENT, if (theirs && n == 0) "$who · $time" else ""))
                    }
                }
            }
        }
    }

    private fun MutableList<Row>.steps(key: String, all: List<Msg>, last: Boolean) {
        val open = "$key.fold" in known.open
        if (all.size > 3) add(Fold("$key.fold", all.size, open))
        all.forEachIndexed { n, m ->
            if (all.size > 3 && !open && !(last && n >= all.size - 2)) return@forEachIndexed
            val (name, arg) = if (m.how == "tool") m.text.substringBefore('\t') to m.text.substringAfter('\t', "") else calm(m.text) to ""
            add(Step("$key.$n", name, arg, "$key.$n" in known.open))
        }
    }

    private fun isStep(m: Msg) = m.how == "tool" || m.how == "note" && m.text.startsWith("⚙")

    // ---- cards ----

    private fun buttons(t: Task): List<Pair<String, String>> {
        val b = t.json.optJSONArray("buttons") ?: return listOf()
        return (0 until b.length()).map { b.getJSONArray(it).let { x -> x.getString(0) to x.getString(1) } }
    }

    private fun card(t: Task, chat: Boolean): Card {
        val copy = t.json.optString("copy")
        val (body, file, trouble) = tail(t.json.optString("body"), copy)
        val (parts, found) = parts(body, copy)
        val word = word(t)
        // In a chat only the message is shown, so only the message can be agreed to there.
        val buttons = buttons(t).filter { if (chat) it.first == "send" else it.first != "close" }
        val both = listOf("approve", "send").all { x -> buttons.any { it.first == x } }
        val out = if (both) found?.copy(label = found.label + "\nChỉ gửi khi bạn bấm Gửi qua Slack.") else found
        val rev = t.json.optInt("rev")
        // Sending that did not work gives the card a new number, but nothing new to read.
        val words = listOf(copy, file, t.json.optString("chat")).plus(parts.map { it.text }).joinToString("\n")
        val was = known.shown[t.id] ?: Seen(rev, words, 0, 0)
        val new = t.waits && was.words != words
        // Buttons rest for a second only when there is something else to agree to. Otherwise a tap would be lost for nothing.
        val seen = Seen(rev, if (t.waits) words else was.words, if (new) now else was.at, if (new) now else was.newAt)
        known.shown[t.id] = seen
        return Card(t.id, rev, if (t.open) calm(t.json.optString("heading")) else "Đã xong", t.json.optString("title"),
            if (chat) listOf() else parts, out, buttons, t.waits, word?.sent == true, chat, t.json.optString("chat"), now - seen.newAt < 8000, now - seen.at < 1000,
            file, trouble, word?.long ?: "", word?.bad == true, if (chat) "" else t.json.optString("helper"))
    }

    private fun flip(type: String, arg: String, name: String, on: Boolean, warning: String): Flip {
        val id = "$type:$arg"
        val asked = known.asked[id]
        if (asked != null && (asked.first == on || now - asked.second > 12 * 3_600_000)) known.asked.remove(id, asked)
        // The command is still on its way for ten minutes. After that the computer would not follow it any more.
        val open = known.asked[id]?.takeIf { now - it.second <= GIVE_UP }
        return Flip(type, arg, name, on, open?.first, warning, late = open != null && now - open.second > Store.SILENCE)
    }

    private fun ago(at: Long) = if (date.format(at) == date.format(now)) clock.format(at) else date.format(at)

    companion object {
        /** Marks a tapped choice among the owner's own words. */
        const val PICK = "❯ "
        /** The computer's buttons, as the notification writes them down. */
        private val PICKS = listOf("Duyệt, làm đi", "Gửi qua Slack", "Push nhánh", "Kết thúc việc", "Dừng và kết thúc việc")
        const val CANCEL = "Huỷ gửi"
        /** So many days are listed with everything that repeats. */
        private const val NEAR = 14L
        private val OFTEN = listOf("daily", "weekdays", "weekly")
        /** From here on a context counts as nearly full. */
        const val FULL_AT = 80
        const val LEAVING = "Đang chuyển lựa chọn, chờ máy tính nhận…"
        const val LATE = "Quá 10 phút máy mới nhận được thì nó không tự gửi, không duyệt, không bật gì, mà hỏi lại bạn."
        const val UNHEARD = "Máy tính chưa trả lời sau 1 phút. Có thể máy đang tắt hoặc mất mạng. $LATE"
        const val LOADING = "Đang tải lại từ máy tính…"
        const val LOADED = "Đã tải lại lúc"
        private const val GIVE_UP = 600_000L
        const val NOTIFY = "Mở cài đặt thông báo"
        const val OTHERS = "Xem việc khác"
        const val LESS = "Ẩn việc khác"
        const val RELOAD = "Tải lại từ máy tính"
        val MINE = listOf("me", "auto", "wait", "fail")
        private const val ALL = "Ai nhắn riêng cho bạn cũng được trả lời ngay bằng tên bạn, không hỏi lại. Muốn chừa ai thì mở chat người đó rồi tắt."
        private fun what(where: String) = "Có tin mới trong $where, trợ lý hỏi Claude trong đúng repo (chỉ đọc) rồi gửi câu trả lời bằng tên bạn, không hỏi lại.\n\n" +
            "Việc cần xem DB, log hay sửa code vẫn chờ bạn. Người kia xong chuyện thì nó tự dừng."

        private const val TROUBLE = "⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC\n"
        private val TAIL = Regex("(?:\\n\\nKÈM FILE\\n([^\\n]+))?(?:\\n\\n$TROUBLE([\\s\\S]+))?")
        /** The last try to send it failed, and it is still here. */
        fun failed(t: Task) = t.waits && (t.json.optString("heading").startsWith("⚠") || TROUBLE in t.json.optString("body"))

        /** Takes off what the computer writes under the text to send: the file that goes with it, and why the last try failed. */
        fun tail(body: String, copy: String): Triple<String, String, String> {
            var at = if (copy.isEmpty()) -1 else body.indexOf("\n$copy")
            while (at >= 0) {
                val end = at + 1 + copy.length
                TAIL.matchEntire(body.substring(end))?.let { return Triple(body.take(end), it.groupValues[1], it.groupValues[2]) }
                at = body.indexOf("\n$copy", at + 1)
            }
            return Triple(body, "", "")
        }

        private val NAMES = linkedMapOf("TÓM TẮT" to "Tóm tắt", "REPO" to "Repo", "SẼ GIAO CHO CLAUDE" to "Sẽ giao cho Claude", "PLAN" to "Kế hoạch",
            "KẾT QUẢ" to "Kết quả", "CODE ĐÃ SỬA" to "Code đã sửa", "XEM CODE TRÊN MÁY" to "Xem code trên máy", "FILE ĐÃ TẠO" to "File đã tạo", "CÂU HỎI" to "Câu hỏi")
        private val LABEL = Regex("(?:^|\\n\\n)(${NAMES.keys.joinToString("|")})\\n")

        /** Splits the card the computer wrote. Whatever is not recognised stays in view as it is. */
        fun parts(body: String, copy: String): Pair<List<Part>, Part?> {
            var rest = body
            var out: Part? = null
            if (copy.isNotEmpty()) {
                val head = body.removeSuffix("\n$copy")
                val at = if (head == body) -1 else maxOf(head.lastIndexOf("SẼ GỬI "), head.lastIndexOf("TRẢ LỜI GỢI Ý"))
                val real = at == 0 || at > 1 && head.startsWith("\n\n", at - 2)
                if (real) rest = head.take((at - 2).coerceAtLeast(0))
                out = Part(if (!real) "Câu trả lời" else head.substring(at).replace("SẼ GỬI VÀO THREAD Ở", "Sẽ gửi vào thread ở")
                    .replace("SẼ GỬI CHO", "Sẽ gửi cho").replace("TRẢ LỜI GỢI Ý", "Gợi ý trả lời"), copy)
            }
            val found = LABEL.findAll(rest).toList()
            val parts = buildList {
                rest.substring(0, found.firstOrNull()?.range?.first ?: rest.length).trim().takeIf { it.isNotEmpty() }?.let { add(Part("", it)) }
                found.forEachIndexed { i, m -> add(Part(NAMES[m.groupValues[1]]!!, rest.substring(m.range.last + 1, found.getOrNull(i + 1)?.range?.first ?: rest.length).trim('\n'))) }
            }
            return parts to out
        }

        /** The words without the pictures the computer puts in front of them. */
        fun calm(s: String) = s.replace(Regex("^[\\p{So}\\p{Cn}\\uFE0F\\u200D\\s]+"), "")
        /** One line for a list, without markdown marks. */
        fun flat(s: String) = s.replace(Regex("\\*\\*|`|(?m)^\\s*(#+|-)\\s"), "").replace(Regex("\\s+"), " ").trim()
        private fun why(m: Msg) = m.why.ifEmpty { "không rõ lý do" }.replaceFirstChar { it.lowercase() }
    }
}
