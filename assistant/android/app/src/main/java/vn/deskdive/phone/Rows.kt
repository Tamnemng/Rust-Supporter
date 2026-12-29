package vn.deskdive.phone

import android.animation.ObjectAnimator
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.os.Build
import android.os.SystemClock
import android.text.SpannableString
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.*
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.*
import androidx.recyclerview.widget.RecyclerView

internal class Hold(v: View, val bind: (Row) -> Unit) : RecyclerView.ViewHolder(v)

/** Draws the rows. Views are made once per kind and filled again while scrolling. */
internal class Rows(private val a: MainActivity) : RecyclerView.Adapter<Hold>() {
    var rows = listOf<Row>()

    override fun getItemCount() = rows.size
    override fun getItemViewType(i: Int) = KINDS.indexOf(rows[i].javaClass)
    override fun onBindViewHolder(h: Hold, i: Int) = h.bind(rows[i])
    override fun onCreateViewHolder(parent: ViewGroup, type: Int): Hold = when (KINDS[type]) {
        Head::class.java -> head()
        Plain::class.java -> plain()
        Item::class.java -> item()
        Switching::class.java -> switching()
        Mine::class.java -> mine()
        Said::class.java -> said()
        Note::class.java -> note()
        Step::class.java -> step()
        Fold::class.java -> fold()
        Live::class.java -> live()
        Days::class.java -> days()
        Slot::class.java -> slot()
        Facts::class.java -> facts()
        Thing::class.java -> thing()
        Reading::class.java -> reading()
        else -> card()
    }.apply { itemView.layoutParams = RecyclerView.LayoutParams(FULL, WRAP) }

    private fun color(t: Tone) = a.getColor(when (t) {
        Tone.ACCENT -> R.color.accent; Tone.GOOD -> R.color.good; Tone.SOFT -> R.color.soft; Tone.ALERT -> R.color.alert
    })
    private fun dot() = a.words("●", 11f).apply { gravity = Gravity.CENTER_HORIZONTAL; importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO }
    private fun gutter(top: Int = 0) = LinearLayout.LayoutParams(a.dp(22), WRAP).apply { topMargin = a.dp(top) }

    private fun head(): Hold {
        val v = a.words("", 13f, R.color.soft, bold = true).apply {
            pad(16, 16, 16, 2); if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
        }
        return Hold(v) { r -> r as Head; v.text = if (r.count > 0) "${r.text} · ${r.count}" else r.text }
    }

    private fun plain(): Hold {
        val title = a.words("", 17f, bold = true).apply { pad(0, 24, 0, 6) }
        val text = a.words("", 15f, R.color.soft).apply { setLineSpacing(0f, 1.15f) }
        val acts = a.column()
        return Hold(a.column(title, text, acts).apply { pad(16, 4, 16, 8) }) { r ->
            r as Plain
            title.text = r.title; title.show(r.title.isNotEmpty())
            text.text = r.text
            acts.removeAllViews()
            r.actions.forEach { s ->
                acts.addView(a.action(s) { a.example(s) }.apply { maxLines = 3; gravity = Gravity.CENTER_VERTICAL or Gravity.START; pad(12, 14) },
                    LinearLayout.LayoutParams(WRAP, WRAP).apply { topMargin = a.dp(4) })
            }
        }
    }

    private fun item(): Hold {
        val dot = dot()
        val title = a.words("", 16f, lines = 2)
        val time = a.words("", 12f, R.color.soft).apply { pad(10, 3, 0, 0) }
        val under = a.words("", 13f, R.color.soft, lines = 1)
        val tag = a.words("", 12f, R.color.accent, bold = true, lines = 1).apply { pad(8, 0, 0, 0) }
        val badge = a.words("", 12f, R.color.on_accent, bold = true).apply { background = a.shape(R.color.accent, 9); pad(7, 1) }
        val v = LinearLayout(a).apply {
            pad(12, 9, 16, 9); minimumHeight = a.dp(56); background = a.press(); accessibilityDelegate = AsButton
            addView(dot, gutter(4))
            addView(a.column(
                LinearLayout(a).apply { addView(title, grow()); addView(time) },
                a.row().apply {
                    pad(0, 3, 0, 0)
                    addView(under, grow()); addView(tag)
                    addView(badge, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginStart = a.dp(8) })
                },
            ), grow())
        }
        return Hold(v) { r ->
            r as Item
            dot.setTextColor(color(r.tone)); beat(dot, r.moving)
            title.text = r.title
            title.setTextColor(a.getColor(if (r.dim) R.color.soft else R.color.ink))
            title.typeface = if (r.tone == Tone.ACCENT || r.tone == Tone.ALERT) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
            time.text = r.time; under.text = r.under
            under.setTextColor(a.getColor(if (r.tone == Tone.ALERT) R.color.alert else if (r.tone == Tone.ACCENT && r.moving) R.color.accent else R.color.soft))
            tag.text = r.tag; tag.show(r.tag.isNotEmpty())
            tag.setTextColor(a.getColor(if (r.alert) R.color.alert else if (r.task == 0 && r.open.startsWith("session:")) R.color.soft else R.color.accent))
            badge.text = "${r.badge}"; badge.show(r.badge > 0)
            badge.contentDescription = "${r.badge} tin mới"
            v.setOnClickListener { a.open(r.open) }
            if (r.task > 0) with(a) { v.onHeld { a.taskMenu(r.task, r.title) } }
            else { v.setOnLongClickListener(null); v.isLongClickable = false }
            v.accessibilityDelegate = if (r.task == 0) AsButton else object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, i: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, i)
                    i.addAction(AccessibilityNodeInfo.AccessibilityAction(AccessibilityNodeInfo.ACTION_LONG_CLICK, "Kết thúc hoặc chép"))
                }
            }
        }
    }

    /** A slow blink while something is running. Android turns it off with the other animations. */
    private fun beat(v: View, on: Boolean) {
        (v.tag as? ObjectAnimator)?.cancel()
        v.alpha = 1f
        v.tag = if (!on) null else ObjectAnimator.ofFloat(v, View.ALPHA, 1f, .25f).apply {
            duration = 800; repeatCount = ObjectAnimator.INFINITE; repeatMode = ObjectAnimator.REVERSE; start()
        }
    }

    override fun onViewRecycled(h: Hold) = stopBeat(h.itemView)
    private fun stopBeat(v: View) {
        (v.tag as? ObjectAnimator)?.cancel()
        if (v is ViewGroup) for (i in 0 until v.childCount) stopBeat(v.getChildAt(i))
    }

    private fun switching(): Hold {
        val title = a.words("", 16f, lines = 3)
        val under = a.words("", 13f, R.color.soft, lines = 2).apply { pad(0, 3, 0, 0) }
        val switch = a.toggle()
        val v = a.row().apply {
            pad(16, 8, 12, 8); minimumHeight = a.dp(60); background = a.press(); accessibilityDelegate = AsButton
            addView(a.column(title, under), grow().apply { marginEnd = a.dp(12) }); addView(switch)
        }
        return Hold(v) { r ->
            r as Switching
            title.web(a.md.links(r.title)); under.text = r.under
            v.setOnClickListener { a.open("thread:${r.flip.arg}") }
            switch.contentDescription = "Tự trả lời: ${r.title}"
            switch.isChecked = r.flip.turning ?: r.flip.on
            switch.alpha = if (r.flip.turning != null) .55f else 1f
            switch.setOnClickListener { switch.isChecked = r.flip.turning ?: r.flip.on; a.flip(r.flip) }
        }
    }

    private fun mine(): Hold {
        val text = a.words("", 15f).apply { setLineSpacing(0f, 1.12f) }
        val note = a.words("", 12f, R.color.soft).apply { pad(0, 4, 0, 0) }
        val again = a.action("") {}.apply { setPadding(0, 0, a.dp(12), 0) }
        val body = LinearLayout(a).apply {
            background = a.press(a.shape(R.color.card)); pad(12, 10)
            addView(a.words(">", 15f, R.color.accent, mono = true, bold = true).apply { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO }, gutter())
            addView(a.column(text, note).apply { addView(again, LinearLayout.LayoutParams(WRAP, WRAP)) }, grow())
        }
        return Hold(FrameLayout(a).apply { pad(12, 8); addView(body) }) { r ->
            r as Mine
            text.web(a.md.links(r.text))
            note.text = r.note; note.show(r.note.isNotEmpty())
            note.setTextColor(a.getColor(if (r.failed) R.color.alert else R.color.soft))
            again.show(r.act.isNotEmpty()); again.text = r.act
            again.setOnClickListener { if (r.act == Pages.CANCEL) a.cancel(r.cid) else a.again(r.id) }
            with(a) { body.onHeld { a.grab(r.text) } }
        }
    }

    private fun code() = a.words("", 13f, mono = true).apply { pad(12, 10); setLineSpacing(0f, 1.1f) }
    private fun side(code: View) = HorizontalScrollView(a).apply { background = a.shape(R.color.code, 6, R.color.line); addView(code); isHorizontalScrollBarEnabled = false }

    private fun said(): Hold {
        val dot = dot()
        val label = a.words("", 13f, R.color.soft, bold = true, lines = 1).apply { pad(0, 6, 0, 2) }
        val text = a.words("", 15f).apply { setLineSpacing(0f, 1.18f) }
        val code = code()
        val side = side(code)
        val v = LinearLayout(a).apply {
            pad(12, 4, 16, 4)
            addView(dot, gutter(4)); addView(a.column(label, text, side), grow())
        }
        return Hold(v) { r ->
            r as Said
            dot.text = if (r.first && r.label.isEmpty()) "●" else ""; dot.setTextColor(color(r.tone))
            label.text = r.label; label.show(r.label.isNotEmpty())
            side.show(r.block.code); text.show(!r.block.code)
            if (r.block.code) { code.web(r.block.text); side.scrollTo(0, 0) } else text.web(r.block.text)
            listOf(v, text, code).forEach { with(a) { it.onHeld { a.grab(if (it === code) r.block.text.toString() else r.raw) } } }
        }
    }

    private fun note(): Hold {
        val v = a.words("", 13f, R.color.soft).apply { pad(34, 6, 16, 6); setLineSpacing(0f, 1.12f) }
        return Hold(v) { r -> r as Note; v.web(a.md.links(r.text)); with(a) { v.onHeld { a.grab(r.text) } }; v.setTextColor(a.getColor(if (r.alert) R.color.alert else R.color.soft)) }
    }

    private fun step(): Hold {
        val dot = dot().apply { setTextColor(a.getColor(R.color.good)) }
        val text = a.words("", 13f, mono = true)
        val v = LinearLayout(a).apply { pad(12, 5, 16, 5); background = a.press(); addView(dot, gutter()); addView(text, grow()) }
        return Hold(v) { r ->
            r as Step
            text.web(SpannableString(if (r.arg.isEmpty()) r.name else "${r.name}(${r.arg})").apply {
                if (r.arg.isNotEmpty()) {
                    setSpan(StyleSpan(Typeface.BOLD), 0, r.name.length, 0)
                    setSpan(ForegroundColorSpan(a.getColor(R.color.soft)), r.name.length, length, 0)
                }
                Links.mark(this) // after the colour, which would cover theirs
            })
            // A short one fits and stays compact; a long one shows two lines and opens with a tap.
            val long = r.arg.length > 40
            text.maxLines = if (r.whole) Int.MAX_VALUE else 2
            text.ellipsize = if (r.whole) null else android.text.TextUtils.TruncateAt.END
            v.minimumHeight = if (long) a.dp(48) else 0
            v.setOnClickListener(if (long) View.OnClickListener { a.unfold(r.key) } else null)
            v.isClickable = long
            with(a) { v.onHeld { a.grab(r.arg.ifEmpty { r.name }) } }
        }
    }

    private fun fold(): Hold {
        val v = a.words("", 13f, R.color.soft, mono = true).apply {
            pad(34, 0, 16, 0); minHeight = a.dp(48); gravity = Gravity.CENTER_VERTICAL; background = a.press(); accessibilityDelegate = AsButton
        }
        return Hold(v) { r ->
            r as Fold
            v.text = if (r.open) "${r.count} bước · thu gọn" else "${r.count} bước · xem hết"
            v.setOnClickListener { a.unfold(r.key) }
        }
    }

    private fun live(): Hold {
        val dot = dot().apply { setTextColor(a.getColor(R.color.accent)) }
        val text = a.words("", 14f, R.color.accent, mono = true, lines = 1)
        val time = Chronometer(a).apply { textSize = 14f; typeface = Typeface.MONOSPACE; setTextColor(a.getColor(R.color.soft)); pad(8, 0) }
        val stop = a.action("Dừng", R.color.alert) { a.stop() }
        val v = a.row().apply {
            pad(12, 4, 12, 4); minimumHeight = a.dp(56)
            addView(dot, gutter()); addView(text); addView(time, grow()); addView(stop)
        }
        return Hold(v) { r ->
            r as Live
            beat(dot, true)
            text.text = "${r.text}…"
            time.visibility = if (r.since > 0) View.VISIBLE else View.INVISIBLE
            if (r.since > 0) { time.base = SystemClock.elapsedRealtime() - (System.currentTimeMillis() - r.since).coerceAtLeast(0); time.start() } else time.stop()
            stop.show(r.stop.isNotEmpty())
        }
    }

    // ---- the calendar ----

    private fun days(): Hold {
        val label = a.words("", 15f, bold = true).apply {
            gravity = Gravity.CENTER; minHeight = a.dp(48); pad(2, 4); background = a.press(); accessibilityDelegate = AsButton
        }
        val back = a.icon(R.drawable.back, "Ngày trước") {}
        val on = a.icon(R.drawable.back, "Ngày sau") {}.apply { rotation = 180f }
        val month = a.words("", 14f, R.color.soft, bold = true).apply { gravity = Gravity.CENTER }
        val earlier = a.icon(R.drawable.back, "Tháng trước", R.color.soft) {}
        val later = a.icon(R.drawable.back, "Tháng sau", R.color.soft) {}.apply { rotation = 180f }
        val cells = List(42) { a.words("", 14f).apply { gravity = Gravity.CENTER; minHeight = a.dp(48); setLineSpacing(0f, .85f); accessibilityDelegate = AsButton } }
        val grid = a.column(
            a.row().apply { addView(earlier); addView(month, grow()); addView(later) },
            LinearLayout(a).apply { listOf("T2", "T3", "T4", "T5", "T6", "T7", "CN").forEach { addView(a.words(it, 12f, R.color.soft).apply { gravity = Gravity.CENTER }, grow()) } },
        )
        val weeks = cells.chunked(7).map { w -> LinearLayout(a).also { l -> w.forEach { l.addView(it, grow()) }; grid.addView(l) } }
        val today = a.action("Về hôm nay") { a.look(null, null) }
        val v = a.column(a.row().apply { addView(back); addView(label, grow()); addView(on) }, grid, today).apply { pad(12, 0) }
        (today.layoutParams as LinearLayout.LayoutParams).apply { width = WRAP; gravity = Gravity.CENTER_HORIZONTAL }
        return Hold(v) { r ->
            r as Days
            label.text = "${r.label} ${if (r.month == null) "▾" else "▴"}"
            label.contentDescription = "${r.label}. " + if (r.month == null) "Mở lịch tháng" else "Đóng lịch tháng"
            label.setOnClickListener { a.look(if (r.chosen) r.day else null, if (r.month == null) java.time.YearMonth.from(r.day) else null) }
            fun go(d: java.time.LocalDate) = a.look(d, r.month?.let { java.time.YearMonth.from(d) })
            back.setOnClickListener { go(r.day.minusDays(1)) }
            on.setOnClickListener { go(r.day.plusDays(1)) }
            today.show(r.chosen)
            grid.show(r.month != null)
            val m = r.month ?: return@Hold
            month.text = "Tháng ${m.monthValue}/${m.year}"
            earlier.setOnClickListener { a.look(if (r.chosen) r.day else null, m.minusMonths(1)) }
            later.setOnClickListener { a.look(if (r.chosen) r.day else null, m.plusMonths(1)) }
            val first = m.atDay(1).minusDays(m.atDay(1).dayOfWeek.value - 1L)
            weeks.forEachIndexed { i, w -> w.show(first.plusDays(i * 7L) <= m.atEndOfMonth()) }
            cells.forEachIndexed { i, c ->
                val d = first.plusDays(i.toLong())
                val n = r.counts[d] ?: 0
                val here = r.chosen && d == r.day
                c.text = SpannableString("${d.dayOfMonth}\n${if (n > 0) "•" else " "}").apply { if (n > 0 && !here) setSpan(ForegroundColorSpan(a.getColor(R.color.accent)), length - 1, length, 0) }
                c.setTextColor(a.getColor(if (here) R.color.on_accent else if (d == r.today) R.color.accent else if (java.time.YearMonth.from(d) == m) R.color.ink else R.color.soft))
                c.typeface = if (d == r.today || here) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
                c.background = a.press(if (here) a.shape(R.color.accent, 8) else if (d == r.today) a.shape(R.color.card, 8) else null)
                c.contentDescription = named(d, r.today) + if (n > 0) ", $n lịch" else ""
                c.isSelected = here
                c.setOnClickListener { a.look(d, m) }
            }
        }
    }

    private fun slot(): Hold {
        val from = a.words("", 14f, mono = true, bold = true, lines = 1)
        val to = a.words("", 12f, R.color.soft, mono = true, lines = 1).apply { pad(0, 3, 0, 0) }
        val time = a.column(from, to).apply { minimumWidth = a.dp(62) }
        val title = a.words("", 16f, lines = 2)
        val under = a.words("", 13f, R.color.soft, lines = 2).apply { pad(0, 3, 0, 0) }
        val tick = CheckBox(a).apply { minHeight = a.dp(48); minimumHeight = a.dp(48); minWidth = a.dp(48); minimumWidth = a.dp(48); gravity = Gravity.CENTER
            buttonTintList = ColorStateList(arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()), intArrayOf(a.getColor(R.color.good), a.getColor(R.color.soft))) }
        val v = a.row().apply {
            pad(16, 7, 8, 7); minimumHeight = a.dp(56); background = a.press(); accessibilityDelegate = AsButton
            addView(time, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginEnd = a.dp(10); gravity = Gravity.TOP }); addView(a.column(title, under), grow().apply { marginEnd = a.dp(8) }); addView(tick)
        }
        return Hold(v) { r ->
            r as Slot
            val on = "đang" in r.mark
            from.text = r.from; to.text = r.to; to.show(r.to.isNotEmpty()); time.show(r.from.isNotEmpty())
            from.typeface = if (r.from.firstOrNull()?.isDigit() == true) Typeface.create(Typeface.MONOSPACE, Typeface.BOLD) else Typeface.DEFAULT_BOLD
            from.setTextColor(a.getColor(if (r.late) R.color.alert else if (r.dim) R.color.soft else if (on) R.color.accent else R.color.ink))
            title.text = r.title
            title.setTextColor(a.getColor(if (r.dim) R.color.soft else R.color.ink))
            title.typeface = if (on) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
            title.paintFlags = if (r.done) title.paintFlags or android.graphics.Paint.STRIKE_THRU_TEXT_FLAG else title.paintFlags and android.graphics.Paint.STRIKE_THRU_TEXT_FLAG.inv()
            under.text = SpannableString(listOf(r.mark, r.under).filter(String::isNotEmpty).joinToString(" · ")).apply {
                if (r.mark.isNotEmpty()) { setSpan(ForegroundColorSpan(a.getColor(R.color.accent)), 0, r.mark.length, 0); setSpan(StyleSpan(Typeface.BOLD), 0, r.mark.length, 0) }
                if (r.bad) r.mark.indexOf(CLASH).let { setSpan(ForegroundColorSpan(a.getColor(R.color.alert)), it, it + CLASH.length, 0) }
            }
            under.show(under.text.isNotEmpty())
            // Beside a single line the hour stands level with it.
            (time.layoutParams as LinearLayout.LayoutParams).gravity = if (under.text.isEmpty()) Gravity.CENTER_VERTICAL else Gravity.TOP
            tick.show(r.todo)
            tick.isChecked = r.done
            tick.contentDescription = if (r.done) "Đã xong: ${r.title}" else "Đánh dấu xong: ${r.title}"
            tick.setOnClickListener { a.tick(r.id, r.time, !r.done) }
            v.setOnClickListener { a.open("event:${r.id}:${r.time}") }
        }
    }

    private fun facts(): Hold {
        val v = a.column()
        return Hold(FrameLayout(a).apply { pad(16, 8); addView(v) }) { r ->
            r as Facts
            v.removeAllViews()
            fun text(s: String, size: Float = 16f, bold: Boolean = false) = a.words("", size, bold = bold).apply { web(a.md.links(s)); setLineSpacing(0f, 1.15f); with(a) { onHeld { a.grab(s) } } }
            v.addView(text(r.title, 20f, true))
            if (r.state.isNotEmpty()) v.addView(a.words(r.state, 14f, if (r.done) R.color.good else R.color.accent, bold = true).apply { pad(0, 6, 0, 0) })
            r.parts.forEach { p ->
                v.addView(a.words(p.label, 13f, if (p.label == "Trùng giờ với") R.color.alert else R.color.soft, bold = true).apply { pad(0, 16, 0, 3) })
                v.addView(text(p.text))
            }
            v.addView(a.choices(listOfNotNull(
                if (r.todo) Choice(if (r.done) "Đánh dấu chưa xong" else "Đánh dấu đã xong", main = !r.done) { a.tick(r.id, r.time, !r.done) } else null,
                Choice("Sửa", main = !r.todo) { a.editEvent(r.id) },
                Choice("Xoá", danger = true) { a.dropEvent(r.id, r.time) },
            )).apply { pad(0, 20, 0, 0) })
        }
    }

    // ---- the team and what it remembers ----

    private fun thing(): Hold {
        val title = a.words("", 16f, bold = true, lines = 2)
        val text = a.words("", 15f).apply { setLineSpacing(0f, 1.15f) }
        val under = a.words("", 13f, R.color.soft).apply { pad(0, 4, 0, 0) }
        val state = a.words("", 13f, bold = true).apply { pad(0, 4, 0, 0); accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
        val switch = a.toggle()
        val acts = Flow(a)
        val v = a.column(
            LinearLayout(a).apply { addView(a.column(title, text, under, state), grow()); addView(switch, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginStart = a.dp(12) }) }, acts,
        ).apply { pad(16, 10, 16, 8) }
        return Hold(v) { r ->
            r as Thing
            title.text = r.title; title.show(r.title.isNotEmpty())
            text.text = r.text; text.show(r.text.isNotEmpty())
            text.setTextColor(a.getColor(if (r.title.isNotEmpty() || r.dim) R.color.soft else R.color.ink))
            title.setTextColor(a.getColor(if (r.dim) R.color.soft else R.color.ink))
            under.text = r.under; under.show(r.under.isNotEmpty())
            state.text = r.state; state.show(r.state.isNotEmpty())
            state.setTextColor(a.getColor(if (r.bad) R.color.alert else R.color.accent))
            val flip = if (r.tap == "learning") "learning" else "flip"
            switch.show(r.on != null)
            switch.contentDescription = r.title
            switch.isChecked = r.on == true; switch.alpha = if (r.turning) .55f else 1f
            switch.setOnClickListener { switch.isChecked = r.on == true; a.did(r, flip) }
            acts.removeAllViews(); acts.show(r.actions.isNotEmpty())
            r.actions.forEach { (what, name) -> acts.addView(a.action(name, when (what) { "drop" -> R.color.alert; "edit", "forget" -> R.color.ink; else -> R.color.accent }) { a.did(r, what) }) }
            v.background = if (r.tap.isEmpty()) null else a.press()
            v.accessibilityDelegate = if (r.tap.isEmpty()) null else AsButton
            v.minimumHeight = if (r.tap.isEmpty()) 0 else a.dp(56)
            v.setOnClickListener(if (r.tap.isEmpty()) null else View.OnClickListener { a.did(r, r.tap) })
            v.isClickable = r.tap.isNotEmpty()
        }
    }

    private fun reading(): Hold {
        val v = a.column().apply { pad(16, 4, 16, 12) }
        return Hold(v) { r ->
            r as Reading
            v.removeAllViews()
            fun bar(b: Bar, color: Int) {
                v.addView(a.row().apply { pad(0, 10, 0, 4); addView(a.words(b.name, 15f, bold = true), grow()); addView(a.words(b.value, 14f, mono = true).apply { pad(8, 0, 0, 0) }) })
                if (b.pct >= 0) v.addView(a.gauge(b.pct, color), LinearLayout.LayoutParams(FULL, a.dp(6)))
                if (b.under.isNotEmpty()) v.addView(a.words(b.under, 13f, R.color.soft).apply { pad(0, 4, 0, 0) })
            }
            r.times.forEach { bar(it, R.color.good) }
            if (r.parts.isNotEmpty()) v.addView(a.words("Trung bình mỗi lần chạy, 7 ngày qua", 13f, R.color.soft, bold = true).apply { pad(0, 20, 0, 0) })
            r.parts.forEach { bar(it, R.color.accent) }
        }
    }

    private fun card(): Hold {
        val v = a.column()
        return Hold(FrameLayout(a).apply { pad(12, 10); addView(v) }) { r -> r as Card; v.removeAllViews(); fill(v, r) }
    }

    private fun fill(v: LinearLayout, r: Card) {
        val wrong = r.trouble.isNotEmpty() || r.bad
        v.background = if (r.ask) a.shape(R.color.bg, 10, if (wrong) R.color.alert else R.color.accent) else null
        if (r.ask) v.pad(14, 14) else v.pad(4, 0)
        fun exact(s: String, mono: Boolean = false, shown: CharSequence = a.md.links(s)) = a.words("", if (mono) 13f else 15f, mono = mono).apply {
            web(shown); setLineSpacing(0f, 1.15f); with(a) { onHeld { a.grab(s) } }
        }
        fun label(s: String, color: Int = R.color.soft) = v.addView(a.words(s, 13f, color, bold = true).apply { pad(0, if (v.childCount == 0) 0 else 14, 0, 4) })
        if (!r.chat) {
            v.addView(a.words(if (r.helper.isEmpty()) r.heading else "${r.heading} · ${r.helper}", 13f, if (wrong) R.color.alert else if (r.ask || r.heading != "Đã xong") R.color.accent else R.color.soft, mono = true, bold = true))
            if (r.title.isNotEmpty()) v.addView(a.words("", 18f, bold = true).apply { web(a.md.links(r.title)); pad(0, 4, 0, 0) })
        }
        // On a long card the buttons may be far below, so what became of a tap is said at both ends.
        if (r.word.isNotEmpty() && !r.chat) v.addView(a.words(r.word, 14f, if (r.bad) R.color.alert else R.color.accent, bold = true).apply { pad(0, 6, 0, 0) })
        if (r.trouble.isNotEmpty()) v.addView(a.column(
            a.words("Lần gửi trước chưa được", 14f, R.color.alert, bold = true),
            exact(r.trouble).apply { pad(0, 4, 0, 0) },
        ).apply { background = a.shape(R.color.card, 8, R.color.alert); pad(12, 10) }, LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = a.dp(if (v.childCount == 0) 0 else 12) })
        r.parts.forEach { p ->
            if (p.label.isNotEmpty()) label(p.label)
            if (p.label in PATHS) v.addView(exact(p.text, true))
            else a.md.blocks(p.text).forEachIndexed { i, b ->
                v.addView(if (b.code) side(code().apply { web(b.text); with(a) { onHeld { a.grab("${b.text}") } } }) else exact(p.text, shown = b.text),
                    LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = a.dp(if (i > 0) 8 else if (p.label.isEmpty()) 10 else 0) })
            }
        }
        // Never shortened: this is what the owner agrees to.
        r.out?.let { o ->
            val (first, rest) = o.label.substringBefore('\n') to o.label.substringAfter('\n', "")
            label(first, R.color.accent)
            if (rest.isNotEmpty()) v.addView(a.words(rest, 13f, R.color.soft).apply { pad(0, 0, 0, 6) })
            v.addView(exact(o.text).apply { background = a.shape(R.color.card); pad(12, 10) }, LinearLayout.LayoutParams(FULL, WRAP))
            if (r.file.isNotEmpty()) { label("Gửi kèm file", R.color.accent); v.addView(exact(r.file, true)) }
        }
        if (!r.ask) return
        if (r.moved) v.addView(a.words("Nội dung vừa đổi, bạn xem lại nhé.", 14f, R.color.alert, bold = true).apply {
            pad(0, 14, 0, 0); accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        })
        if (r.word.isNotEmpty()) v.addView(a.row().apply {
            pad(0, 14, 0, if (r.sent) 4 else 0)
            if (r.sent) addView(ProgressBar(a).apply { indeterminateTintList = ColorStateList.valueOf(a.getColor(R.color.accent)) }, LinearLayout.LayoutParams(a.dp(20), a.dp(20)).apply { marginEnd = a.dp(10) })
            addView(a.words(r.word, 14f, if (r.bad) R.color.alert else R.color.accent, bold = true).apply { accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }, grow())
        })
        if (r.sent) return
        val main = r.buttons.firstOrNull { it.first.startsWith("allow:") }?.first ?: listOf("approve", "send", "push", "calendar").firstOrNull { x -> r.buttons.any { it.first == x } }
        val all = r.buttons.map { (act, name) -> Choice(name, act == main) { a.pick(r, act, name) } }.toMutableList()
        if (r.out != null && r.buttons.any { it.first == "send" }) all += Choice("Sửa câu này rồi gửi") { a.edit(r) }
        if (r.chat) {
            all += Choice("Mở việc này") { a.open("task:${r.id}") }
        } else all += Choice(if (main == null) "Trả lời" else "Sửa bằng lời", main == null) { a.unedit(); a.type("") }
        if (r.out != null && r.buttons.none { it.first == "send" }) all += Choice("Chép câu trả lời") { a.copy(r.out.text) }
        all += Choice("Kết thúc việc", danger = true) { a.end(r.id) }
        v.addView(a.choices(all, on = !r.held).apply { pad(0, 12, 0, 0) })
    }

    private companion object {
        val KINDS = listOf(Head::class.java, Plain::class.java, Item::class.java, Switching::class.java, Mine::class.java, Said::class.java,
            Note::class.java, Step::class.java, Fold::class.java, Live::class.java, Card::class.java, Days::class.java, Slot::class.java, Facts::class.java, Thing::class.java, Reading::class.java)
        const val CLASH = "trùng giờ"
        val PATHS = listOf("Repo", "Xem code trên máy", "File đã tạo")
    }
}

internal fun MainActivity.toggle() = Switch(this).apply {
    minHeight = dp(48); minimumHeight = dp(48); minimumWidth = dp(56)
    val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
    thumbTintList = ColorStateList(states, intArrayOf(getColor(R.color.accent), getColor(R.color.soft)))
    trackTintList = ColorStateList(states, intArrayOf(getColor(R.color.accent), getColor(R.color.soft)))
}
