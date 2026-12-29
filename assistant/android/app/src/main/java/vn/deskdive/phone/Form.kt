package vn.deskdive.phone

import android.app.DatePickerDialog
import android.app.Dialog
import android.app.TimePickerDialog
import android.graphics.drawable.InsetDrawable
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.temporal.ChronoUnit

/** Writes or changes one item of the calendar. `j` is the message for the computer, always as it now stands; `was` how it began. */
internal class Form(private val a: MainActivity, private val j: JSONObject, private val was: String, private val save: (JSONObject) -> Unit) {
    private val fresh = j.optInt("event") == 0
    private val whole = a.column()
    private val word = a.words("", 14f, R.color.alert, bold = true).apply { pad(0, 12, 0, 0); accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
    /** Shown only after a try to save; until then nobody has done anything wrong. */
    private var tried = false
    val changed get() = "$j" != was

    private val todo get() = j.optString("kind") == "todo"
    private val all get() = j.optBoolean("all_day")
    private val start get() = wall(j.optString("start"))
    private val end get() = wall(j.optString("end"))

    val dialog: Dialog

    init {
        val name = text("title", if (fresh) "Tên, ví dụ: họp với khách" else "Tên", 200)
        val rest = a.column()
        listOf(text("place", "Ở đâu, hoặc link họp", 500), text("people", "Với ai", 500), text("note", "Ghi chú", 4000, 2))
            .forEach { rest.addView(it, LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = a.dp(8) }) }
        val body = a.column()
        body.addView(a.row().also(::kinds))
        body.addView(name, LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = a.dp(8) })
        body.addView(whole); body.addView(rest); body.addView(word)
        body.addView(a.choices(listOf(Choice("Lưu", main = true) { done() })).apply { pad(0, 10, 0, 0) })
        draw()
        dialog = a.sheet(if (fresh) "Thêm vào lịch" else "Sửa lịch", if (!fresh && j.optString("repeat").isNotEmpty()) "Lịch này lặp lại. Sửa ở đây là sửa mọi lần." else "", listOf(), body, "Thôi, không lưu")
        dialog.setCanceledOnTouchOutside(false)
    }

    private fun kinds(r: LinearLayout) {
        r.removeAllViews()
        listOf("event" to "Lịch hẹn", "todo" to "Việc cần làm").forEach { (k, name) ->
            r.addView(chip(name, (k == "todo") == todo) {
                if ((k == "todo") != todo) {
                    val usual = usual(todo)
                    j.put("kind", k)
                    if ("${j.opt("remind")}" == "$usual") j.put("remind", usual(todo))
                    if (todo) j.put("end", "")
                    else if (start == null) j.put("start", wall(soon())).put("end", wall(soon().plusHours(1)))
                    else if (!all) j.put("end", wall(start!!.plusHours(1)))
                    kinds(r); draw()
                }
            }, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginEnd = a.dp(8) })
        }
    }

    private fun text(key: String, says: String, most: Int, lines: Int = 1): EditText = a.field(says, lines).apply {
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT or if (lines > 1 || key == "place") InputType.TYPE_TEXT_FLAG_MULTI_LINE else 0
        if (key == "place") { isSingleLine = false; maxLines = 3 }
        contentDescription = null
        setText(j.optString(key)); setSelection(length())
        filters = arrayOf(InputFilter.LengthFilter(maxOf(most, length()))) // what the computer keeps
        typed { j.put(key, it); check() }
    }

    private fun chip(name: String, on: Boolean, tap: () -> Unit) = a.action(name, if (on) R.color.accent else R.color.soft, tap).apply {
        isSelected = on; typeface = if (on) android.graphics.Typeface.DEFAULT_BOLD else android.graphics.Typeface.DEFAULT
        skin(a.press(InsetDrawable(a.shape(R.color.bg, 16, if (on) R.color.accent else R.color.line), 0, a.dp(6), 0, a.dp(6))))
    }

    /** Side by side as far as the width goes. */
    private fun chips(all: List<TextView>) = Flow(a).apply { all.forEach(::addView) }

    private fun line(label: String, vararg parts: View) = a.row().apply {
        minimumHeight = a.dp(48)
        addView(a.words(label, 15f, R.color.soft), grow())
        parts.forEach { addView(it, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginStart = a.dp(8) }) }
    }
    private fun label(s: String) = a.words(s, 13f, R.color.soft, bold = true).apply { pad(0, 12, 0, 2) }

    /** Everything about time. Drawn anew when one of it changes, as the others follow. */
    private fun draw() {
        whole.removeAllViews()
        val today = now().toLocalDate()
        val s = start
        val e = end
        fun day(d: LocalDate, says: String, set: (LocalDate) -> Unit) = a.action(near(d, today).let { if (it.count { c -> c == '/' } > 1) it.substringAfterLast(' ') else it }) { DatePickerDialog(a, { _, y, m, n -> set(LocalDate.of(y, m + 1, n)); draw() }, d.year, d.monthValue - 1, d.dayOfMonth).show() }
            .apply { contentDescription = "$says ${named(d, today)}" }
        fun time(t: LocalDateTime, says: String, set: (LocalDateTime) -> Unit) = a.action("${two(t.hour)}:${two(t.minute)}") { TimePickerDialog(a, { _, h, m -> set(t.withHour(h).withMinute(m)); draw() }, t.hour, t.minute, true).show() }
            .apply { contentDescription = "$says ${two(t.hour)}:${two(t.minute)}" }
        whole.addView(View(a), LinearLayout.LayoutParams(FULL, a.dp(8)))
        if (s == null) {
            whole.addView(line("Hẹn ngày", a.action("Chọn ngày") { DatePickerDialog(a, { _, y, m, n ->
                val d = LocalDate.of(y, m + 1, n)
                j.put("start", wall(if (d == today) soon() else d.atTime(9, 0))); draw() }, today.year, today.monthValue - 1, today.dayOfMonth).show() }))
            check()
            return
        }
        whole.addView(line("Cả ngày", a.toggle().apply {
            isChecked = all; contentDescription = "Cả ngày"
            setOnClickListener { whole(!all); draw() }
        }).apply { background = a.press(); setOnClickListener { whole(!all); draw() } })
        whole.addView(line(if (todo) "Lúc" else "Bắt đầu", *listOfNotNull(day(s.toLocalDate(), "Ngày bắt đầu") { move(it.atTime(s.toLocalTime())) }, if (all) null else time(s, "Giờ bắt đầu") { move(it) }).toTypedArray()))
        if (e != null) whole.addView(line("Kết thúc", *listOfNotNull(day(e.toLocalDate(), "Ngày kết thúc") { j.put("end", wall(it.atTime(e.toLocalTime()))) }, if (all) null else time(e, "Giờ kết thúc") { j.put("end", wall(it)) }).toTypedArray()))
        else if (!todo) whole.addView(line("Kết thúc", a.action("Chưa rõ") { j.put("end", wall(if (all) s else s.plusHours(1))); draw() }))
        if (e != null && !all || todo) whole.addView(a.row().apply {
            gravity = Gravity.END
            if (todo) addView(a.action("Bỏ ngày giờ", R.color.soft) { j.put("start", "").put("end", "").put("all_day", false); draw() })
            else addView(a.action("Không cần giờ kết thúc", R.color.soft) { j.put("end", ""); draw() })
        })

        whole.addView(label("Nhắc trước"))
        val on = numbers()
        whole.addView(chips((listOf(0L, 5, 10, 15, 30, 60, 1440) + on).distinct().sorted().map { n ->
            chip(before(n).removePrefix("trước ").replaceFirstChar(Char::uppercase), n in on) { j.put("remind", JSONArray((if (n in on) on - n else on + n).sortedDescending())); draw() }
        }))
        if (on.isEmpty()) whole.addView(a.words("Không nhắc.", 13f, R.color.soft))
        else if (all) whole.addView(a.words("Cả ngày thì tính từ 08:00.", 13f, R.color.soft))

        whole.addView(label("Lặp lại"))
        val repeat = j.optString("repeat")
        whole.addView(chips(listOf("" to "Không", "daily" to "Hằng ngày", "weekdays" to "Thứ 2 tới 6", "weekly" to "Hằng tuần", "monthly" to "Hằng tháng", "yearly" to "Hằng năm").map { (k, name) ->
            chip(name, k == repeat) { j.put("repeat", k); if (k.isEmpty()) j.put("until", ""); draw() }
        }))
        if (repeat.isNotEmpty()) {
            val until = date(j.optString("until"))
            val first = until ?: s.toLocalDate().plusMonths(1)
            whole.addView(line("Lặp tới hết", *listOfNotNull(
                (if (until != null) day(until, "Lặp tới hết") { j.put("until", "$it") } else a.action("Không hạn") {
                    DatePickerDialog(a, { _, y, m, n -> j.put("until", "${LocalDate.of(y, m + 1, n)}"); draw() }, first.year, first.monthValue - 1, first.dayOfMonth).show() }),
                if (until != null) a.action("Không hạn", R.color.soft) { j.put("until", ""); draw() } else null).toTypedArray()))
        }
        check()
    }

    private fun numbers() = j.optJSONArray("remind").let { r -> (0 until (r?.length() ?: 0)).map { r!!.getLong(it) } }

    /** The end goes along, so an appointment keeps its length. */
    private fun move(to: LocalDateTime) {
        val s = start!!
        end?.let { j.put("end", wall(it.plusMinutes(ChronoUnit.MINUTES.between(s, to)))) }
        j.put("start", wall(to))
    }

    private var hours: Pair<String, String>? = null
    private fun whole(on: Boolean) {
        val s = start!!
        if (on) {
            hours = j.optString("start") to j.optString("end")
            j.put("start", wall(s.toLocalDate().atStartOfDay()))
            // To its last day; one that ends at midnight does not touch the day after.
            end?.let { e -> maxOf(e.minusMinutes(1).toLocalDate(), s.toLocalDate()).let { d -> j.put("end", if (d == s.toLocalDate()) "" else wall(d.atStartOfDay())) } }
        } else {
            val (a, b) = hours ?: ("" to "")
            val t = s.toLocalDate().atTime(wall(a)?.toLocalTime() ?: java.time.LocalTime.of(9, 0))
            j.put("start", wall(t))
            val length = if (wall(a) != null && wall(b) != null) ChronoUnit.MINUTES.between(wall(a), wall(b)) else 60
            j.put("end", if (todo || hours != null && b.isEmpty()) "" else wall(t.plusMinutes(length)))
        }
        j.put("all_day", on)
    }

    private fun check(): Boolean {
        val (wrong, warning) = Agenda.check(j, now())
        word.text = if (wrong.isNotEmpty() && (tried || wrong != "Bạn chưa ghi tên.")) wrong else warning
        word.show(word.text.isNotEmpty())
        word.setTextColor(a.getColor(if (wrong.isNotEmpty() && word.text == wrong) R.color.alert else R.color.accent))
        return wrong.isEmpty()
    }

    private fun done() {
        tried = true
        if (!check()) return
        val out = JSONObject("$j")
        out.put("title", out.optString("title").trim().replace(Regex("\\s+"), " "))
        listOf("place", "people", "note").forEach { out.put(it, out.optString(it).trim()) }
        if (start == null) out.put("remind", JSONArray()).put("repeat", "").put("until", "").put("all_day", false).put("end", "")
        dialog.dismiss()
        save(out)
    }

    companion object {
        private fun usual(todo: Boolean) = JSONArray(if (todo) listOf(0) else listOf(15, 0))
        private fun soon(): LocalDateTime = now().plusHours(1).withMinute(0)

        fun new(at: LocalDateTime): JSONObject = JSONObject().put("type", "event_save").put("event", 0).put("rev", 0).put("kind", "event").put("title", "").put("place", "").put("people", "").put("note", "")
            .put("start", wall(at)).put("end", wall(at.plusHours(1))).put("all_day", false).put("remind", usual(false)).put("repeat", "").put("until", "")

        fun of(e: Event): JSONObject = JSONObject().put("type", "event_save").put("event", e.id).put("rev", e.rev).put("kind", if (e.todo) "todo" else "event").apply {
            listOf("title", "place", "people", "note", "start", "end").forEach { put(it, e.json.optString(it)) }
        }.put("all_day", e.allDay).put("remind", JSONArray(e.remind)).put("repeat", e.repeat).put("until", e.json.optString("until"))
    }
}

internal fun now(): LocalDateTime = local(System.currentTimeMillis())

/** Lays small things side by side and goes on in the next line when the width is used up. */
internal class Flow(c: android.content.Context) : android.view.ViewGroup(c) {
    private val gap = c.dp(8)
    private fun place(width: Int, put: ((View, Int, Int) -> Unit)? = null): Int {
        var x = 0; var y = 0; var high = 0
        for (i in 0 until childCount) getChildAt(i).let { v ->
            if (x > 0 && x + v.measuredWidth > width) { x = 0; y += high; high = 0 }
            put?.invoke(v, x, y)
            x += v.measuredWidth + gap
            high = maxOf(high, v.measuredHeight)
        }
        return y + high
    }
    override fun onMeasure(w: Int, h: Int) {
        val width = MeasureSpec.getSize(w)
        for (i in 0 until childCount) getChildAt(i).measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.AT_MOST), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        setMeasuredDimension(width, place(width))
    }
    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) { place(r - l) { v, x, y -> v.layout(x, y, x + v.measuredWidth, y + v.measuredHeight) } }
}
