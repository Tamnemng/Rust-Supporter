package vn.deskdive.phone

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.app.NotificationManager
import android.content.*
import android.content.res.ColorStateList
import android.graphics.drawable.InsetDrawable
import android.net.Uri
import android.os.*
import android.provider.Settings
import android.text.InputType
import android.view.*
import android.view.inputmethod.InputMethodManager
import android.widget.*
import android.window.OnBackInvokedCallback
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.zxing.integration.android.IntentIntegrator
import org.json.JSONObject
import java.text.Normalizer
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Four tabs: work, Slack, Claude sessions, the calendar. A chat, task, session, appointment or the assistant opens on top as a "box".
 * A loader thread turns the store into a Page; this class only shows pages and sends what the owner does.
 */
class MainActivity : Activity() {
    private val store by lazy { Store.get(this) }
    private val own by lazy { getSharedPreferences("screen", MODE_PRIVATE) }
    /** Kept when the phone is turned. */
    private val known by lazy { @Suppress("DEPRECATION") (lastNonConfigurationInstance as? Known) ?: Known() }
    @Deprecated("Deprecated in Java")
    override fun onRetainNonConfigurationInstance(): Any = known
    internal val md by lazy { Markdown(this) }
    private val pages by lazy { Pages(store, md, known) }
    internal val loader = Handler(HandlerThread("pages").apply { start() }.looper)
    private val ui = Handler(Looper.getMainLooper())
    private val dirty = AtomicBoolean()

    private var tab = 0
    private var box: String? = null
    private var from: String? = null // the channel an open thread was reached from
    @Volatile internal var place = "tab0"
        private set
    private var page: Page? = null
    internal val drafts = HashMap<String, String>()
    /** Drafts of the assistant being reworded here, by place: task, rev, chat, label, and what was typed before. */
    private val edits = HashMap<String, JSONObject>()
    /** Where a page was left: "offset rev key" of the first row, or "end rev key" of the last one. `rev` is of the card at its end. */
    private val spots = HashMap<String, String>()
    private val watched = HashMap<String, Long>()
    private var stuck = true

    private lateinit var root: LinearLayout
    private lateinit var back: View
    private lateinit var title: TextView
    private lateinit var under: TextView
    private lateinit var corner: LinearLayout
    private lateinit var plan: LinearLayout
    private lateinit var room: LinearLayout
    private lateinit var notice: TextView
    private lateinit var halves: LinearLayout
    private lateinit var list: RecyclerView
    private lateinit var down: View
    private lateinit var palette: LinearLayout
    private lateinit var paletteFrame: View
    private lateinit var chips: LinearLayout
    private lateinit var composer: View
    private lateinit var editing: View
    private lateinit var goes: TextView
    private lateinit var input: EditText
    private lateinit var tabs: LinearLayout
    private lateinit var pairing: View
    private val adapter by lazy { Rows(this) }
    private val line by lazy { list.layoutManager as LinearLayoutManager }

    internal fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        known.pingAt = own.getLong("ping", 0)
        build()
        if (Build.VERSION.SDK_INT in 30..34) window.setDecorFitsSystemWindows(false)
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
        if (saved == null) { recall(); follow(intent) } else {
            tab = saved.getInt("tab"); box = saved.getString("box"); from = saved.getString("from")
            saved.getBundle("drafts")?.let { b -> b.keySet().forEach { drafts[it] = b.getString(it) ?: "" } }
            saved.getBundle("spots")?.let { b -> b.keySet().forEach { spots[it] = b.getString(it)!! } }
            saved.getBundle("edits")?.let { b -> b.keySet().forEach { edits[it] = JSONObject(b.getString(it)!!) } }
        }
        arrive()
        if (store.key != null) ready()
        saved?.getStringArray("form")?.let { known.form = known.form ?: (JSONObject(it[0]) to it[1]) }
        known.form?.let { (j, was) -> form(j, was) }
        when (val folder = saved?.getString("asking")) { null -> Unit; "" -> pickFolder(); else -> firstPrompt(folder) }
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        keep()
        out.putInt("tab", tab); out.putString("box", box); out.putString("from", from)
        out.putBundle("drafts", Bundle().apply { drafts.forEach { (k, v) -> putString(k, v) } })
        out.putBundle("spots", Bundle().apply { spots.forEach { (k, v) -> putString(k, v) } })
        out.putBundle("edits", Bundle().apply { edits.forEach { (k, v) -> putString(k, "$v") } })
        out.putString("asking", asking)
        known.form?.let { (j, was) -> out.putStringArray("form", arrayOf("$j", was)) }
    }

    /** Words typed and not sent outlive the app. */
    private fun remember() {
        keep()
        own.edit().putString("drafts", JSONObject(drafts.filterValues { it.isNotEmpty() } as Map<*, *>).toString()).putString("edits", JSONObject(edits as Map<*, *>).toString()).apply()
    }

    private fun recall() {
        fun all(name: String) = JSONObject(own.getString(name, null) ?: "{}")
        all("drafts").let { j -> j.keys().forEach { drafts[it] = j.getString(it) } }
        all("edits").let { j -> j.keys().forEach { edits[it] = j.getJSONObject(it) } }
    }

    override fun onNewIntent(i: Intent) {
        super.onNewIntent(i)
        if (i.getStringExtra("box") == null) return
        keep(); follow(i); arrive()
    }

    private fun follow(i: Intent) {
        val b = i.getStringExtra("box") ?: return
        box = b; tab = if (b.startsWith("chat:")) 1 else if (b.startsWith("session:")) 2 else if (b.startsWith("event:")) 3 else 0
    }

    private fun ready() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != 0)
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        LinkService.start(this)
        refill()
    }

    /** The system may have dropped the alarm, and a change may have been left when the app was killed. */
    private fun bells() = loader.post { Bells(applicationContext).run(); if (store.agenda.waiting() > 0) posted() }

    private fun refill() = loader.post { if (store.needsSync()) sync() }

    override fun onStart() {
        super.onStart()
        store.onChange = { load() }
        showing = box ?: ""
        box?.let { b -> loader.post { Notifier.clear(this, b) } }
        refill()
        bells()
        ping()
        askUsage()
        tick.run()
    }

    /** Also comes after the system's own question about notifications. */
    override fun onResume() {
        super.onResume()
        val m = getSystemService(NotificationManager::class.java)
        known.muted = !m.areNotificationsEnabled() || m.getNotificationChannel("ask")?.importance == NotificationManager.IMPORTANCE_NONE
        load()
    }

    override fun onStop() {
        remember()
        showing = null
        store.onChange = null
        ui.removeCallbacks(tick)
        super.onStop()
        // Turning the phone also comes here, and then the screen is back at once.
        if (!isChangingConfigurations) applicationContext.let { c -> ui.postDelayed({ Updater.look(c) }, 5_000) }
    }

    override fun onDestroy() {
        question?.setOnDismissListener(null)
        question?.dismiss()
        loader.looper.quitSafely()
        super.onDestroy()
    }

    /** Times and "no answer yet" change without any message. */
    private val tick = object : Runnable {
        override fun run() { load(); ui.postDelayed(this, 10_000) }
    }

    /** Asks the computer whether it is there. The relay counts messages, so at most once in five minutes. */
    private fun ping() {
        val now = System.currentTimeMillis()
        if (store.key == null || now - known.pingAt in 0..300_000) return
        known.pingAt = now
        own.edit().putLong("ping", now).apply()
        // One that never left says nothing about the computer.
        send(JSONObject().put("type", "ping").put("app", packageManager.getPackageInfo(packageName, 0).versionName), quiet = true, failed = { known.pingAt = 0; own.edit().remove("ping").apply() })
    }

    // ---- moving around ----

    /** From a thread back to its channel's list of threads, if that is where it was opened. */
    private fun out() = if (box?.startsWith("thread:") == true) open(from, 0) else open(null)

    internal fun open(b: String?, half: Int? = null) {
        keep()
        if (b?.startsWith("thread:") == true) from = box
        box = b
        if (b == null) getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(input.windowToken, 0)
        arrive(half)
    }

    private fun choose(i: Int) {
        if (i == 3 && known.day != null && tab == 3 && box == null) return look(null, null)
        if (i == tab && box == null) return list.smoothScrollToPosition(0)
        keep()
        tab = i; box = null
        arrive()
        if (i == 2 && System.currentTimeMillis() - listedAt > 60_000) sessions(quiet = true)
    }

    @Volatile private var listedAt = 0L
    private fun sessions(quiet: Boolean = false) {
        listedAt = System.currentTimeMillis()
        if (!quiet) store.syncAt = listedAt
        send(JSONObject().put("type", "sessions"), quiet, failed = { listedAt = 0; if (!quiet) store.syncAt = 0 })
    }

    /** What was said on the computer since the last visit. One the computer has not heard of has nothing to tell. */
    private fun log(sid: String) {
        val now = System.currentTimeMillis()
        if (store.key == null || own.contains("new:$sid") || now - (logged[sid] ?: 0) in 0..60_000) return
        logged[sid] = now
        send(JSONObject().put("type", "session_log").put("sid", sid), quiet = true, failed = { logged.remove(sid) })
    }

    private fun keep() {
        drafts[place] = input.text.toString()
        if (page?.place != place) return
        val rev = ending(adapter.rows)
        if (page?.stick == true && !list.canScrollVertically(1)) adapter.rows.lastOrNull()?.let { spots[place] = "end $rev ${it.key}" }
        else line.findFirstVisibleItemPosition().takeIf { it >= 0 }?.let { spots[place] = "${line.findViewByPosition(it)!!.top} $rev ${adapter.rows[it].key}" }
    }

    /** The version of the card a page ends with, 0 without one. */
    private fun ending(rows: List<Row>) = (rows.lastOrNull() as? Card)?.takeIf { it.ask }?.rev ?: 0

    /** Back to where the page was left. False when that is gone, or something newer is to be decided. */
    private fun back(p: Page): Boolean {
        val (at, rev, key) = spots[p.place]?.split(" ", limit = 3) ?: return false
        if (rev != "${ending(p.rows)}") return false
        val i = p.rows.indexOfLast { it.key == key }
        if (i < 0 || at == "end" && i < p.rows.size - 1) return false
        if (at == "end") line.scrollToPosition(i) else line.scrollToPositionWithOffset(i, at.toInt() - list.paddingTop)
        stuck = p.stick && at == "end"
        return true
    }

    /** `half` is the side of a channel to show; without it the channel opens on what is new. */
    private fun arrive(half: Int? = null) {
        place = box ?: "tab$tab"
        known.shown.clear()
        if (half != null) known.halves[place.drop(5)] = half else known.halves.remove(place.drop(5))
        if (store.onChange != null) showing = box ?: ""
        val draft = drafts[place] ?: ""
        if (input.text.toString() != draft) { input.setText(draft); input.setSelection(draft.length) }
        over(false); bar()
        if (place.startsWith("session:")) log(place.drop(8))
        if (place == "team") lists("helpers") else if (place == "memory") lists("memory")
        loader.post(make)
        // After the page, which is what marks a thread as read.
        box?.let { b -> loader.post { Notifier.clear(this, b) } }
    }

    private fun leave() = when {
        over -> over(false)
        paletteFrame.visibility == View.VISIBLE -> input.setText("")
        box != null -> out()
        tab == 3 && (known.day != null || known.month != null) -> look(null, null)
        tab != 0 -> choose(0)
        else -> finish()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() = leave()

    /** On the first screen the system's own back animation is left alone. */
    private var caught: Any? = null
    private fun backs() {
        if (Build.VERSION.SDK_INT < 33) return
        val want = box != null || tab != 0 || paletteFrame.visibility == View.VISIBLE
        if (want == (caught != null)) return
        if (want) caught = OnBackInvokedCallback { leave() }.also { onBackInvokedDispatcher.registerOnBackInvokedCallback(0, it) }
        else { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(caught as OnBackInvokedCallback); caught = null }
    }

    // ---- loading: many changes in a row make one new page ----

    internal fun load() { if (dirty.compareAndSet(false, true)) loader.postDelayed(make, 40) }

    /** Pages that are ready, in their order. A row that is drawn anew under a finger loses the tap, so they wait for it. */
    private val ready = ArrayDeque<() -> Unit>()
    private fun drain() {
        if (pressed && System.currentTimeMillis() - pressedAt < 1500) return ui.postDelayed(::drain, 50).let {}
        while (true) (ready.removeFirstOrNull() ?: return)()
    }

    private var made: Page? = null // loader thread only
    private var pressed = false
    private var pressedAt = 0L
    private var touch = 0
    private var finger = false
    private var still = true
    private var downX = 0f
    private var downY = 0f

    /**
     * What a long press does. Android calls it one after 0.4 s, and lets the finger slide sideways meanwhile, so a finger
     * that rests before it scrolls opened the menu to copy. Here it has to stay in its place for [HOLD].
     */
    internal fun held(v: View, then: () -> Unit): Boolean {
        // From a screen reader or a keyboard, where nothing slides.
        if (!finger) { then(); return true }
        val mine = touch
        v.postDelayed({
            if (finger && still && touch == mine && v.isAttachedToWindow) {
                v.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS, HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING)
                then()
            }
        }, HOLD - ViewConfiguration.getLongPressTimeout())
        return true
    }

    /** A long press that has to be meant. */
    internal fun View.onHeld(then: () -> Unit) {
        isHapticFeedbackEnabled = false
        setOnLongClickListener { held(this, then) }
    }

    override fun dispatchTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> { pressed = true; pressedAt = System.currentTimeMillis(); touch++; finger = true; still = true; downX = e.x; downY = e.y }
            MotionEvent.ACTION_POINTER_DOWN -> still = false
            MotionEvent.ACTION_MOVE -> if (maxOf(Math.abs(e.x - downX), Math.abs(e.y - downY)) > ViewConfiguration.get(this).scaledTouchSlop) still = false
        }
        if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) finger = false
        when (e.actionMasked) {
            // The click itself is posted, so it comes after this.
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> ui.postDelayed({ pressed = false }, 50)
        }
        return super.dispatchTouchEvent(e)
    }

    private val make = Runnable {
        dirty.set(false)
        val at = place
        if (store.key == null) return@Runnable ui.post { pairing.show(true); root.show(false) }.let {}
        val new = runCatching { pages.page(at) }.getOrElse {
            Page(at, "Có lỗi", "", Tone.ALERT, listOf(Plain("Không mở được màn này: $it", "", listOf(Pages.RELOAD))))
        }
        val old = made
        made = new
        val diff = if (old?.place != at) null else DiffUtil.calculateDiff(object : DiffUtil.Callback() {
            override fun getOldListSize() = old.rows.size
            override fun getNewListSize() = new.rows.size
            override fun areItemsTheSame(o: Int, n: Int) = old.rows[o].let { it.javaClass == new.rows[n].javaClass && it.key == new.rows[n].key }
            override fun areContentsTheSame(o: Int, n: Int) = old.rows[o] == new.rows[n]
        }, false)
        ui.post {
            ready.addLast { if (new.place == place) show(new, diff?.takeIf { old === page }) }
            drain()
        }
    }

    private fun show(p: Page, diff: DiffUtil.DiffResult?) {
        val moved = page?.place != p.place
        val changed = ending(p.rows) != ending(adapter.rows)
        val grew = p.rows.size != adapter.rows.size || p.rows.lastOrNull()?.key != adapter.rows.lastOrNull()?.key
        page = p
        pairing.show(false); root.show(true)
        back.show(box != null)
        title.text = p.title
        title.typeface = android.graphics.Typeface.create(if (p.place == "tab0") "monospace" else "sans-serif", android.graphics.Typeface.BOLD)
        under.text = if (box == null) "● ${p.under}" else p.under
        under.show(p.under.isNotEmpty())
        under.setTextColor(getColor(when (p.tone) { Tone.GOOD -> R.color.good; Tone.ACCENT -> R.color.accent; Tone.ALERT -> R.color.alert; else -> R.color.soft }))
        corner(p); plan(); room(p.room)
        meter?.let(::fill)
        if (notice.text.toString() != p.notice) notice.text = p.notice
        notice.setTextColor(getColor(if (p.notice.startsWith(Pages.LOADING) || p.notice.startsWith(Pages.LOADED)) R.color.soft else R.color.alert))
        notice.show(p.notice.isNotEmpty())
        halves(p); chips(p); tabs(p)
        composer.show(p.hint.isNotEmpty())
        // Android does not make the box lower again by itself when a long hint gives way to a short one.
        if (input.hint?.toString() != p.hint) { input.hint = p.hint; input.requestLayout() }
        adapter.rows = p.rows
        if (diff != null) diff.dispatchUpdatesTo(adapter) else adapter.notifyDataSetChanged()
        when {
            moved -> if (!back(p)) { stuck = p.stick; if (p.stick) toEnd(true) else line.scrollToPositionWithOffset(0, 0) }
            // A card that is being read or was just answered stays where it is.
            p.stick && stuck && grew || changed -> if (changed || ending(p.rows) == 0) toEnd(true)
        }
        list.post { pill() }
        watch(p)
        if (p.asks) ping()
        val card = p.rows.lastOrNull { it is Card } as? Card
        if (card?.held == true) ui.postDelayed(::load, 1000)
        // More was said there, but the edited words still go to the same place.
        edits[place]?.let { if (card != null && it.getInt("task") == card.id && it.getString("chat") == card.to && it.getString("label") == card.out?.label) it.put("rev", card.rev) }
        if (asking == "" && folders() != waiting) pickFolder()
    }

    /** A question is shown from its first line; anything else from its last. */
    private fun toEnd(fresh: Boolean) {
        val last = adapter.itemCount - 1
        if (last < 0) return
        if (fresh && (adapter.rows[last] as? Card)?.let { it.ask && !it.sent } == true) return line.scrollToPositionWithOffset(last, 0)
        line.scrollToPosition(last)
        // The same goes for an answer that is longer than the screen. How long it is shows only once it is laid out.
        val first = if (fresh && adapter.rows[last] is Said) adapter.rows.indexOfLast { it is Said && it.first } else return
        list.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                list.viewTreeObserver.removeOnPreDrawListener(this)
                val top = line.findViewByPosition(first)?.top
                if (line.findLastVisibleItemPosition() < 0 || top != null && top >= 0) return true
                line.scrollToPositionWithOffset(first, 0)
                stuck = false
                list.post { pill() }
                return false
            }
        })
    }

    private fun pill() = down.show(page?.stick == true && !stuck && list.canScrollVertically(1))

    /** Tells the computer that this running work is being looked at. */
    private fun watch(p: Page) {
        val now = System.currentTimeMillis()
        if (p.watch == null || showing == null || now - (watched[p.place] ?: 0) < 180_000) return
        watched[p.place] = now
        send(p.watch, quiet = true)
    }

    // ---- the frame around the list ----

    private fun build() {
        back = icon(R.drawable.back, "Quay lại") { out() }
        title = words("", 18f, bold = true, lines = 1)
        under = words("", 13f, R.color.soft, lines = 1)
        corner = row()
        plan = column().apply {
            gravity = Gravity.CENTER; pad(6, 0); minimumWidth = dp(52); minimumHeight = dp(48); background = press(); accessibilityDelegate = AsButton
            setOnClickListener { usage() }
        }
        room = row().apply { pad(16, 0, 16, 8); show(false) }
        notice = words("", 13f, R.color.alert).apply { pad(16, 8); setBackgroundColor(getColor(R.color.card)); accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
        halves = row().apply { pad(12, 0, 12, 4) }
        list = RecyclerView(this).apply {
            id = R.id.list
            layoutManager = LinearLayoutManager(this@MainActivity); adapter = this@MainActivity.adapter
            itemAnimator = null; clipToPadding = false; pad(0, 0, 0, 12); setHasFixedSize(true); isVerticalScrollBarEnabled = true
            addOnScrollListener(object : RecyclerView.OnScrollListener() {
                override fun onScrolled(r: RecyclerView, dx: Int, dy: Int) { if (dy != 0) { stuck = !r.canScrollVertically(1); pill() } }
            })
            // The keyboard came up: keep the newest line above it.
            addOnLayoutChangeListener { _, _, t, _, b, _, t0, _, b0 -> if (b - t < b0 - t0 && stuck && page?.stick == true) post { toEnd(false) } }
        }
        down = icon(R.drawable.down, "Xuống cuối") { stuck = true; toEnd(false); down.show(false) }.apply { background = press(shape(R.color.card, 24, R.color.line)) }
        palette = column().apply { pad(0, 6) }
        paletteFrame = ScrollView(this).apply { addView(palette); background = shape(R.color.bg, 10, R.color.line); isClickable = true; show(false) }
        chips = row().apply { pad(12, 2, 12, 0) }
        input = EditText(this).apply {
            id = R.id.input
            maxLines = 6; textSize = 16f; background = null; pad(0, 12); minHeight = dp(48)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
            setTextColor(getColor(R.color.ink)); setHintTextColor(getColor(R.color.soft))
        }
        val go = icon(R.drawable.up, "Gửi", R.color.on_accent) { submit() }.apply { background = press(InsetDrawable(shape(R.color.accent, 8), dp(5))) }
        val frame = LinearLayout(this).apply {
            gravity = Gravity.BOTTOM
            background = shape(R.color.bg, 10, R.color.line)
            addView(words("/", 18f, R.color.soft, mono = true, bold = true).apply {
                gravity = Gravity.CENTER; contentDescription = "Lệnh"; background = press(); accessibilityDelegate = AsButton
                setOnClickListener { if (input.text.startsWith("/")) input.setText("") else if (input.text.isEmpty()) type("/") else over(!over) }
            }, LinearLayout.LayoutParams(dp(48), dp(48)))
            addView(input, grow()); addView(go)
        }
        input.setOnFocusChangeListener { _, on -> frame.background = shape(R.color.bg, 10, if (on) R.color.accent else R.color.line) }
        input.typed { over(false) }
        goes = words("", 13f, R.color.accent, bold = true)
        editing = row().apply { pad(16, 0, 12, 0); addView(goes, grow()); addView(action("Bỏ sửa") { unedit() }); show(false) }
        composer = FrameLayout(this).apply { pad(12, 6, 12, 8); addView(frame) }
        tabs = LinearLayout(this)
        root = column(
            row().apply {
                minimumHeight = dp(60); pad(4, 4, 8, 4)
                addView(back)
                addView(column(title, under).apply { pad(12, 4, 8, 4); minimumHeight = dp(48); gravity = Gravity.CENTER_VERTICAL; setOnClickListener { heading() } }, grow())
                addView(plan); addView(corner)
            }, notice, halves,
        ).apply {
            addView(FrameLayout(context).apply {
                addView(list, FrameLayout.LayoutParams(FULL, FULL))
                addView(down, FrameLayout.LayoutParams(dp(48), dp(48), Gravity.BOTTOM or Gravity.END).apply { setMargins(0, 0, dp(12), dp(8)) })
                addView(paletteFrame, FrameLayout.LayoutParams(FULL, WRAP, Gravity.BOTTOM).apply { setMargins(dp(12), dp(8), dp(12), 0) })
            }, LinearLayout.LayoutParams(FULL, 0, 1f))
            addView(View(context).apply { setBackgroundColor(getColor(R.color.line)) }, LinearLayout.LayoutParams(FULL, dp(1)))
            addView(HorizontalScrollView(context).apply { isHorizontalScrollBarEnabled = false; addView(chips) })
            addView(editing); addView(composer); addView(room); addView(tabs)
            show(false)
        }
        pairing = ScrollView(this).apply {
            show(false)
            addView(column(
                words("DeskDive", 26f, mono = true, bold = true),
                words("Giao việc cho máy tính của bạn khi bạn không ngồi trước nó.", 17f).apply { pad(0, 8, 0, 28); setLineSpacing(0f, 1.15f) },
                words("Trên máy tính, chạy lệnh", 14f, R.color.soft),
                words("deskdive-assistant pair", 15f, mono = true).apply { background = shape(R.color.code, 6, R.color.line); pad(12, 12) },
                words("rồi quét mã QR hiện ra. Mã này điều khiển được máy tính, đừng gửi cho ai.", 14f, R.color.soft).apply { pad(0, 8, 0, 20); setLineSpacing(0f, 1.15f) },
                choices(listOf(Choice("Quét mã ghép", main = true) { scan() })),
            ).apply { pad(24, 56, 24, 24) })
        }
        setContentView(FrameLayout(this).apply {
            addView(root); addView(pairing)
            setOnApplyWindowInsetsListener { v, i ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val b = i.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime() or WindowInsets.Type.displayCutout())
                    v.setPadding(b.left, b.top, b.right, b.bottom)
                    typing = i.isVisible(WindowInsets.Type.ime())
                    page?.let(::tabs)
                    WindowInsets.CONSUMED
                } else {
                    @Suppress("DEPRECATION")
                    v.setPadding(i.systemWindowInsetLeft, i.systemWindowInsetTop, i.systemWindowInsetRight, i.systemWindowInsetBottom)
                    i
                }
            }
        })
    }

    private var typing = false

    private fun corner(p: Page) {
        val (name, tap) = when {
            p.end -> "Kết thúc" to { end(p.place.drop(5).toInt()) }
            p.whole.isNotEmpty() -> "Cả kênh" to { open("chat:${p.whole}", 1) }
            p.place == "tab2" -> "Phiên mới" to { pickFolder() }
            p.place == "tab3" -> "Thêm" to { newEvent() }
            p.adds -> "Thêm" to { if (p.place == "team") helperForm(null, null) else factForm(null, null) }
            p.place == "assistant" -> "Trạng thái" to { status() }
            else -> "" to {}
        }
        if (corner.tag == p.place + name) return
        corner.tag = p.place + name
        corner.removeAllViews()
        if (name.isNotEmpty()) corner.addView(action(name, if (p.end) R.color.alert else R.color.accent) { tap() })
    }

    /** The limit that will be reached first, always in view. */
    private fun plan() {
        val now = System.currentTimeMillis()
        val u = store.usage
        // "Tuần (Fable)" holds back that model only, so it does not speak for the whole account.
        val m = meters(u, now).filter { it.pct >= 0 }.let { all -> all.filter { '(' !in it.name }.ifEmpty { all } }.maxByOrNull { it.pct }
        val stale = u == null || now - u.at > STALE
        val look = listOf(m?.name, m?.pct, stale)
        if (plan.tag == look) return
        plan.tag = look
        plan.removeAllViews()
        val color = if (m == null || stale) R.color.soft else heat(m.pct)
        plan.addView(words(m?.name?.substringBefore(" (") ?: "Lượt", 11f, R.color.soft, lines = 1).apply { gravity = Gravity.CENTER })
        plan.addView(words(m?.let { "${it.pct}%" } ?: "–", 13f, color, mono = true, bold = true, lines = 1).apply { gravity = Gravity.CENTER })
        plan.addView(gauge(m?.pct ?: 0, color), LinearLayout.LayoutParams(dp(40), dp(4)).apply { topMargin = dp(2) })
        plan.contentDescription = "Lượt dùng Claude: " + (m?.let { "${it.name} đã dùng ${it.pct}%" } ?: "chưa biết")
    }

    /** How full the context is, under the composer as in Claude Code. */
    private fun room(r: Room?) {
        room.show(r != null)
        if (r == null || room.tag == r) return
        room.tag = r
        room.removeAllViews()
        if (r.pct >= 0) room.addView(gauge(r.pct, heat(r.pct, Pages.FULL_AT)), LinearLayout.LayoutParams(dp(56), dp(6)).apply { marginEnd = dp(8) })
        room.addView(words("Ngữ cảnh ${r.words()}" + if (r.pct >= Pages.FULL_AT) " · sắp đầy" else "", 12f, if (r.pct >= Pages.FULL_AT) R.color.alert else R.color.soft, mono = true), grow())
    }

    private var meter: LinearLayout? = null

    private fun usage() {
        askUsage()
        val body = column().also { meter = it; fill(it) }
        sheet("Lượt dùng Claude", "Của tài khoản Claude trên máy tính, tính cả những gì chạy ngoài app này.", listOf(), body).setOnDismissListener { if (meter === body) meter = null }
    }

    /** Costs two relay messages, so at most once in five minutes. */
    private fun askUsage() {
        val now = System.currentTimeMillis()
        val pc = store.computer
        if (store.key == null || now - own.getLong("usage", 0) in 0..300_000 || pc.at > 0 && older(pc.version, "0.3.1")) return
        known.usageAt = now
        own.edit().putLong("usage", now).apply()
        send(JSONObject().put("type", "usage"), quiet = true, failed = { known.usageAt = 0; own.edit().remove("usage").apply() })
    }

    private fun fill(v: LinearLayout) {
        val now = System.currentTimeMillis()
        val u = store.usage
        val all = meters(u, now)
        val (word, bad) = usageWord(u, store.computer, known.usageAt, now)
        val look = all.map { listOf(it.name, it.pct, it.under) } to word
        if (v.tag == look) return
        v.tag = look
        v.removeAllViews()
        all.forEach { m ->
            val color = if (now - u!!.at > STALE) R.color.soft else heat(m.pct)
            v.addView(row().apply {
                pad(0, 10, 0, 6)
                addView(words(m.name, 15f, bold = true), grow())
                addView(words(if (m.pct < 0) "–" else "đã dùng ${m.pct}%", 14f, if (m.pct < 0) R.color.soft else color, mono = true, bold = true))
            })
            v.addView(gauge(maxOf(m.pct, 0), color), LinearLayout.LayoutParams(FULL, dp(8)))
            v.addView(words(m.under, 13f, R.color.soft).apply { pad(0, 6, 0, 6) })
        }
        v.addView(words(word, 14f, if (bad) R.color.alert else R.color.soft).apply { pad(0, 8, 0, 4); accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE })
    }

    private fun halves(p: Page) {
        halves.show(p.halves.isNotEmpty())
        if (halves.tag == p.halves to p.stick) return
        halves.tag = p.halves to p.stick
        halves.removeAllViews()
        p.halves.forEachIndexed { i, s ->
            val on = (i == 1) == p.stick
            halves.addView(action(s, if (on) R.color.accent else R.color.soft) {
                known.halves[p.place.drop(5)] = i
                stuck = true
                loader.post(make)
            }.apply { isSelected = on; skin(press(InsetDrawable(shape(if (on) R.color.card else R.color.bg), 0, dp(6), 0, dp(6)))) })
        }
    }

    private fun chips(p: Page) {
        (chips.parent as View).show(p.flips.isNotEmpty())
        if (chips.tag == p.flips) return
        chips.tag = p.flips
        chips.removeAllViews()
        p.flips.forEach { f ->
            chips.addView(action("${f.name}: ${f.state}", if (f.on) R.color.accent else R.color.soft) { flip(f) }.apply {
                textSize = 13f; typeface = android.graphics.Typeface.DEFAULT
                skin(press(InsetDrawable(shape(R.color.bg, 16, if (f.on) R.color.accent else R.color.line), 0, dp(8), 0, dp(8))))
            }, LinearLayout.LayoutParams(WRAP, WRAP).apply { marginEnd = dp(8) })
        }
    }

    private fun tabs(p: Page) {
        tabs.show(box == null && !typing)
        if (p.badges.isEmpty() || tabs.tag == tab to p.badges) return
        tabs.tag = tab to p.badges
        tabs.removeAllViews()
        listOf("Việc" to R.drawable.tab_work, "Slack" to R.drawable.tab_slack, "Claude" to R.drawable.tab_claude, "Lịch" to R.drawable.tab_agenda).forEachIndexed { i, (name, pic) ->
            val color = if (i == tab) R.color.accent else R.color.soft
            val n = p.badges[i]
            tabs.addView(column(
                ImageView(this).apply { setImageResource(pic); imageTintList = ColorStateList.valueOf(getColor(color)) },
                words(if (n > 0) "$name · $n" else name, 12f, color, bold = i == tab, lines = 1).apply { gravity = Gravity.CENTER },
            ).apply {
                gravity = Gravity.CENTER; pad(0, 7); minimumHeight = dp(56); isSelected = i == tab
                background = press(); accessibilityDelegate = AsButton
                contentDescription = name + when { n == 0 -> ""; i == 0 -> ", $n việc cần bạn"; i == 2 -> ", $n phiên có trả lời mới"; i == 3 -> ", hôm nay còn $n"; else -> ", $n chat có tin mới" }
                setOnClickListener { choose(i) }
            }, grow())
        }
    }

    private fun heading() {
        val all = title.text.toString()
        if (box == null) computer()
        // One line shows only the beginning, and no link can be tapped there. A tap alone copies nothing: the title is
        // where a thumb lands by itself.
        else sheet("Tiêu đề", "", listOf(Choice("Chép") { copy(all) }), words("", 16f).apply { web(md.links(all)) })
    }

    /** What a long press on a link offers. The address is written out, whatever the text of the link said. */
    internal fun linkMenu(url: String) = sheet("Mở link này?", url, listOf(Choice("Mở trong trình duyệt", main = true) { browse(url) }, Choice("Chép địa chỉ") { copy(url) }))

    // ---- commands ----

    private class Command(val name: String, val says: String, val run: () -> Unit)

    private fun all(): List<Command> = buildList {
        page?.let { p ->
            if (p.end) add(Command("kết thúc", "Kết thúc việc này") { end(p.place.drop(5).toInt()) })
            if ((p.rows.lastOrNull() as? Live)?.stop?.isNotEmpty() == true && !p.end) add(Command("dừng", "Dừng phiên đang chạy") { stop() })
        }
        add(Command("tóm tắt", "Hôm nay có gì, việc nào còn mở") { tell("tóm tắt") })
        add(Command("phiên mới", "Mở phiên Claude ở một thư mục") { pickFolder() })
        add(Command("thêm lịch", "Ghi lịch hẹn hay việc cần làm") { newEvent() })
        add(Command("trạng thái", "Bạn đang bận gì, để trợ lý trả lời người khác") { status() })
        add(Command("đội trợ lý", "Có những trợ lý nào, thêm, sửa, bật tắt") { open("team") })
        // An older computer only knows the words.
        add(Command("trí nhớ", "Những điều trợ lý đang nhớ, context đã dùng") { if (store.computer.let { it.at > 0 && older(it.version, Team.SINCE) }) tell("trí nhớ") else open("memory") })
        add(Command("usage", "Đã dùng bao nhiêu lượt Claude, bao giờ tính lại") { usage() })
        add(Command("tải lại", if (place == "tab2") "Lấy lại danh sách phiên" else "Lấy lại mọi thứ từ máy tính") { if (place == "tab2") sessions() else sync() })
        add(Command("tắt mọi tự động", "Từ giờ gì cũng hỏi bạn trước") { send(JSONObject().put("type", "auto_off")) { toast("Đã gửi, chờ máy tính xác nhận") } })
        add(Command("máy tính", "Còn nghe không, link bản web, chạy nền, ghép lại") { computer() })
    }

    private fun plain(s: String) = Normalizer.normalize(s.lowercase(), Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").replace('đ', 'd').replace(" ", "")
    private fun found(s: String) = if (!s.startsWith("/") || edits[place] != null) listOf() else plain(s.drop(1)).let { w -> all().filter { plain(it.name).startsWith(w) } }

    /** The commands lie over words already typed, which stay as they are. */
    private var over = false
    private fun over(on: Boolean) { over = on; commands(if (on) all() else found(input.text.toString())) }

    private fun commands(now: List<Command>) {
        palette.removeAllViews()
        now.forEach { c ->
            palette.addView(column(words("/${c.name}", 14f, R.color.accent, mono = true, bold = true), words(c.says, 13f, R.color.soft)).apply {
                pad(14, 6); minimumHeight = dp(48); gravity = Gravity.CENTER_VERTICAL; background = press(); accessibilityDelegate = AsButton
                setOnClickListener { if (over) over(false) else input.setText(""); c.run() }
            })
        }
        paletteFrame.show(now.isNotEmpty())
        backs()
    }

    private fun tell(words: String) { open("assistant"); say(words) }

    internal fun example(s: String) = if (s == Pages.RELOAD) { if (place == "tab2") sessions() else if (place == "team" || place == "memory") lists(if (place == "team") "helpers" else "memory", again = true) else sync() }
        else if (s == Pages.NOTIFY) startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
        else if (s == Pages.OTHERS || s == Pages.LESS) unfold("others")
        else type(s)

    /** Puts words in the composer and brings up the keyboard. */
    internal fun type(s: String) {
        if (s.isNotEmpty()) { input.setText(s); input.setSelection(s.length) }
        input.requestFocus()
        getSystemService(InputMethodManager::class.java).showSoftInput(input, 0)
    }

    /** Puts the assistant's draft in the composer. What is sent from there goes to the draft's own chat or thread and settles its task. */
    internal fun edit(c: Card) {
        edits[place] = JSONObject().put("task", c.id).put("rev", c.rev).put("chat", c.to).put("thread", store.task(c.id)?.json?.optString("thread") ?: "").put("label", c.out!!.label)
            .put("before", edits[place]?.getString("before") ?: input.text.toString())
        bar()
        type(c.out.text)
    }

    internal fun unedit() {
        val e = edits.remove(place) ?: return
        input.setText(e.getString("before")); input.setSelection(input.length())
        bar()
    }

    private fun bar() {
        val e = edits[place]
        editing.show(e != null)
        if (e != null) goes.text = "Câu bạn sửa " + e.getString("label").substringBefore('\n').let { if (it.startsWith("Sẽ gửi")) it.replaceFirstChar(Char::lowercase) else "sẽ gửi tới ${e.getString("chat")}" }
    }

    internal fun unfold(key: String) { stuck = false; if (!known.open.remove(key)) known.open.add(key); loader.post(make) }

    // ---- sending ----

    private fun send(json: JSONObject, quiet: Boolean = false, failed: () -> Unit = {}, sent: () -> Unit = {}) = net.execute {
        val error = runCatching { store.send(json) }.exceptionOrNull()
        limited(error)
        if (error == null) ui.post(sent) else {
            failed()
            if (!quiet) ui.post { toast("Chưa gửi được: ${reason(error)}") }
        }
        load()
    }

    /** Only a message that got through ends it; having no network says nothing about it. */
    private fun limited(e: Throwable?) {
        if (e == null) known.limitedAt = 0 else if (e.message?.contains("Hết lượt") == true) known.limitedAt = System.currentTimeMillis()
    }

    private fun reason(e: Throwable) = when {
        e is java.net.UnknownHostException || e is java.net.ConnectException || e is java.net.SocketTimeoutException -> "không có mạng"
        else -> e.message ?: "không rõ lý do"
    }

    private fun sync() {
        store.syncAt = System.currentTimeMillis()
        send(JSONObject().put("type", "sync"), failed = { store.synced(false) }) { store.synced(true) }
        load()
    }

    /** Asks for the team or the memory, at most once a minute unless the owner asks. */
    private fun lists(type: String, again: Boolean = false) {
        val now = System.currentTimeMillis()
        if (store.key == null || !again && now - (known.listsAt[type] ?: 0) in 0..60_000) return
        known.listsAt[type] = now
        // It may have been updated since it last told its version.
        if (again) { known.pingAt = 0; ping() }
        send(JSONObject().put("type", type), quiet = !again, failed = { known.listsAt.remove(type) })
        load()
    }

    /** A change to the team or the memory: kept first, so it shows at once and is not lost. Without one, `over` goes again. */
    internal fun change(j: JSONObject?, over: Long = 0) {
        loader.post {
            val w = (if (j != null) store.team.add(j, over) else store.team.again(over)) ?: return@post
            net.execute {
                val e = store.team.send(w)
                limited(e)
                if (e != null) store.team.failed(w.n, reason(e))
                load()
            }
            load()
        }
    }

    /** A question another file asks, so it goes with the screen. */
    internal fun asked(d: Dialog) { question?.dismiss(); question = d.apply { setOnDismissListener { if (question === this) question = null } } }

    private fun submit() {
        val words = input.text.toString().trim()
        if (words.isEmpty()) return
        edits[place]?.let { e ->
            val id = e.getInt("task")
            unedit()
            taken(id, e.getInt("rev"), "send")
            return deliver(box!!, words, JSONObject().put("type", "send").put("task", id).put("rev", e.getInt("rev")).put("chat", e.getString("chat")).put("thread", e.optString("thread")).put("text", words))
        }
        val commands = found(words)
        val one = commands.singleOrNull() ?: commands.firstOrNull { "/${it.name}" == words }
        if (one == null && commands.isNotEmpty()) return // still choosing: never guess which
        input.setText("")
        if (one != null) return one.run()
        if (box == null) open("assistant")
        say(words)
    }

    /** Says it in the open conversation. */
    internal fun say(words: String) {
        val b = box ?: return
        // The computer takes these words as the Push button, which always asks.
        if (b.startsWith("task:") && words.lowercase().trim { !it.isLetter() } in listOf("push", "push đi")) return askPush { deliver(b, words) }
        deliver(b, words)
    }

    private fun askPush(go: () -> Unit) { sheet("Push nhánh này lên server?", "Người khác sẽ thấy code này.", listOf(Choice("Push", main = true) { go() })) }

    private fun deliver(b: String, words: String, json: JSONObject = Store.words(b, words)) {
        stuck = true
        loader.post {
            // The computer has not heard of this session yet, or its first prompt never left.
            if (b.startsWith("session:")) own.getString("new:" + b.drop(8), null)?.let { json.put("type", "new_session").put("cwd", it) }
            store.mine(b, words, json)
            if (json.has("rev")) known.tapped.remove(json.getInt("task")) // from here on the store knows
            deliver(json)
        }
    }

    /** A message that did not leave is marked where it stands, with the reason. */
    private fun deliver(json: JSONObject) {
        val sid = json.optString("sid").takeIf { json.getString("type") == "new_session" }
        if (sid != null) store.apply(JSONObject().put("type", "session_busy").put("sid", sid).put("busy", true))
        net.execute {
            val error = runCatching { store.send(json) }.exceptionOrNull()
            limited(error)
            if (error != null) {
                acted = "" to 0L
                store.news(JSONObject().put("type", "fail").put("cid", json.getString("id")).put("error", reason(error)).put("local", true))
                Notifier(applicationContext).flush() // the owner may have gone elsewhere since
            } else {
                if (sid != null) own.edit().remove("new:$sid").apply()
                if (json.has("rev")) Notifier.later(applicationContext, json.getInt("task"), json.optString("action"))
            }
            load()
        }
    }

    internal fun again(row: Long) {
        loader.post { store.again(row)?.let { known.cancelled.remove(it.getString("id")); deliver(it) } }
    }

    internal fun cancel(cid: String) {
        known.cancelled.add(cid)
        load()
        send(JSONObject().put("type", "cancel").put("cid", cid), failed = { known.cancelled.remove(cid) })
    }

    internal fun flip(f: Flip) {
        val want = !(f.turning ?: f.on)
        val go = {
            known.asked[f.id] = want to System.currentTimeMillis()
            load()
            send(f.json(want), failed = { known.asked.remove(f.id) })
        }
        if (!want) go() else sheet("Bật ${f.name.replaceFirstChar { it.lowercase() }}?", f.warning, listOf(Choice("Bật", main = true) { go() }))
    }

    internal fun pick(c: Card, action: String, label: String) {
        // A second tap while the first is on its way.
        if (adapter.rows.any { it is Card && it.id == c.id && (it.sent || it.rev != c.rev) }) return
        val go = { act(c.id, c.rev, action, label) }
        if (action == "push") askPush(go) else go()
    }

    /** The last choice, so that a second tap of the same finger does nothing. */
    @Volatile private var acted = "" to 0L
    private fun act(id: Int, rev: Int, action: String, label: String) {
        val now = System.currentTimeMillis()
        if (acted.first == "$id $rev $action" && now - acted.second in 0..2000) return
        acted = "$id $rev $action" to now
        taken(id, rev, action)
        deliver("task:$id", Pages.PICK + label, JSONObject().put("type", "action").put("task", id).put("rev", rev).put("action", action))
    }

    /** Shows at once that a choice was taken. What becomes of it is read from the store. */
    private fun taken(id: Int, rev: Int, action: String) {
        known.tapped[id] = Triple(rev, System.currentTimeMillis(), action)
        list.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        if (box == "task:$id") { corner.removeAllViews(); corner.tag = null }
        val was = adapter.rows
        adapter.rows = was.map { r -> when {
            r is Card && r.id == id -> r.copy(sent = true, word = Pages.LEAVING, bad = false)
            r is Item && r.task == id -> r.copy(under = "Đang chuyển lựa chọn · " + r.under.substringAfter(" · "), tone = Tone.ACCENT, moving = true, alert = false)
            r is Live && action == "close" && box == "task:$id" -> r.copy(text = "Đang dừng", stop = "")
            else -> r
        } }
        was.indices.filter { adapter.rows[it] !== was[it] }.forEach(adapter::notifyItemChanged)
        load()
    }

    /** One tap, unless that would cut off work in progress. */
    internal fun end(id: Int) {
        loader.post {
            val t = store.task(id) ?: return@post
            ui.post {
                val go = { act(id, t.json.optInt("rev"), "close", "Kết thúc việc") }
                if (t.waits) go()
                else sheet("Dừng và kết thúc việc này?", "Trợ lý đang làm dở. Phần đã làm giữ nguyên trên máy, không làm tiếp nữa.", listOf(Choice("Dừng và kết thúc", danger = true) { go() }))
            }
        }
    }

    internal fun stop() {
        val b = box ?: return
        if (b.startsWith("task:")) end(b.drop(5).toInt())
        else b.drop(8).let { sid ->
            known.stopping[sid] = System.currentTimeMillis()
            load()
            send(JSONObject().put("type", "stop_session").put("sid", sid), failed = { known.stopping.remove(sid) })
        }
    }

    // ---- the calendar ----

    /** Which day and month the calendar shows; null for what is coming, and for no month. */
    internal fun look(day: java.time.LocalDate?, month: java.time.YearMonth?) {
        val turned = known.day != day
        known.day = day; known.month = month
        loader.post(make)
        if (turned) line.scrollToPositionWithOffset(0, 0)
    }

    private fun posted() { if (store.online) net.execute { store.agendaResend(); load() } }

    /** Kept first, so it shows and rings whether or not it can leave now. */
    private fun plan(j: JSONObject, then: (Int) -> Unit = {}) = loader.post {
        val id = store.agenda.change(j)
        Bells(applicationContext).run()
        ui.post { then(id) }
        posted()
        load()
    }

    internal fun tick(id: Int, time: Long, on: Boolean) {
        list.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        loader.post { store.agenda.event(id)?.let { plan(tick(it, time, on)) } }
    }

    private fun newEvent() {
        // The next full hour today, nine o'clock on another day.
        val now = vn.deskdive.phone.now()
        val at = known.day?.takeIf { it != now.toLocalDate() }?.atTime(9, 0) ?: now.plusHours(1).withMinute(0)
        form(Form.new(at))
    }

    internal fun editEvent(id: Int) { loader.post { store.agenda.event(id)?.let { e -> val j = Form.of(e); ui.post { form(j) } } } }

    /** The form outlives a turned phone. */
    private fun form(j: JSONObject, was: String = "$j") {
        question?.dismiss()
        val now = j to was
        val f = Form(this, j, was) { plan(it) { id -> if (it.optInt("event") != 0 && box?.startsWith("event:") == true) seen(id) } }
        question = f.dialog.apply { setOnDismissListener { if (!isChangingConfigurations && known.form === now) known.form = null; if (question === this) question = null } }
        known.form = now
        f.dialog.setOnCancelListener { if (f.changed) sheet("Bỏ những gì vừa nhập?", "", listOf(Choice("Nhập tiếp", main = true) { form(j, was) }), last = "Bỏ, không lưu") }
    }

    /** After a change the page of an item goes with it to its new time. */
    private fun seen(id: Int) = loader.post {
        val e = store.agenda.event(id) ?: return@post
        val was = Spot.of(place)
        val t = if (e.start == null) 0 else e.starts(was.time - Event.DAY, was.time + Event.DAY).firstOrNull { it == was.time } ?: e.starts(if (e.repeat.isEmpty()) 0 else System.currentTimeMillis(), if (e.repeat.isEmpty()) Long.MAX_VALUE / 2 else System.currentTimeMillis() + 400 * Event.DAY).firstOrNull() ?: 0
        if (place.startsWith("event:")) ui.post { open("event:$id:$t") }
    }

    internal fun dropEvent(id: Int, time: Long) {
        loader.post {
            val e = store.agenda.event(id) ?: return@post
            val json = { day: String -> JSONObject().put("type", "event_drop").put("event", id).put("day", day) }
            val go = { day: String -> plan(json(day)) { if (box?.startsWith("event:") == true) open(null) }; Unit }
            ui.post {
                val name = "Xoá \"${Pages.flat(e.title).take(80)}\"?"
                if (e.repeat.isEmpty()) sheet(name, "Xoá trên cả điện thoại và máy tính.", listOf(Choice("Xoá", danger = true) { go("") }))
                else sheet(name, "Lịch này lặp lại: ${repeats(e)}.", listOf(Choice("Chỉ xoá ${named(e.day(time), now().toLocalDate()).replaceFirstChar(Char::lowercase)}", danger = true) { go(e.key(time)) }, Choice("Xoá mọi lần", danger = true) { go("") }))
            }
        }
    }

    // ---- questions ----

    internal fun taskMenu(id: Int, name: String) {
        sheet(name, "", listOf(Choice("Mở việc này") { open("task:$id") }, Choice("Chép tên việc") { copy(name) }, Choice("Kết thúc việc", danger = true) { end(id) }))
    }

    private fun computer() {
        val pc = store.computer
        val new = Updater.waiting(this)
        val at = java.text.SimpleDateFormat("HH:mm, dd/MM", java.util.Locale.ROOT).format(pc.at)
        sheet("Máy tính", if (pc.at == 0L) "Máy tính chưa trả lời lần nào. Cần trợ lý bản 0.3 đang chạy trên máy tính (deskdive-assistant start)."
            else "Trả lời lần cuối: $at${if (pc.locked) "\nLúc đó máy đang khoá: chưa gõ được tin vào Slack, chưa thao tác được màn hình cho tới khi mở khoá." else ""}\nLúc đó đang chạy: ${pc.running} việc\nBản trợ lý: ${pc.version}\nBản app: ${Updater.version(this)}" + (if (pc.left >= 0) "\nCòn gửi được hôm nay: ${pc.left} tin" else "") +
                "\n\nMỗi lần mở app, điện thoại hỏi lại một lần, cách nhau ít nhất 5 phút.",
            listOfNotNull(new?.let { Choice("Cập nhật app lên ${it.version}", main = true) { toast("Đang tải bản mới…"); Updater.look(applicationContext, now = true) { why -> ui.post { toast(why) } } } },
                Choice(Pages.RELOAD, main = new == null) { sync() }, Choice("Lấy link bản web") { tell("bản web") }, Choice("Cho app chạy nền không bị tắt") { battery() }, Choice("Ghép lại bằng mã QR") { scan() }))
    }

    private fun status() {
        val now = store.status.substringBefore(" (lúc ")
        val f = kept(field("Ví dụ: đang họp tới 4h"), "status").apply { if (text.isEmpty()) { setText(now); setSelection(length()) } }
        fun set(s: String) = drafts.remove("status").let { send(JSONObject().put("type", "status").put("text", s)) { toast("Đã gửi, chờ máy tính ghi lại") } }
        sheet("Bạn đang bận gì?", "Trợ lý dùng câu này khi có người hỏi bạn.", listOf(Choice("Lưu", main = true) { set(f.text.toString().trim()) }, Choice("Đang rảnh") { set("") }), f)
            .setOnDismissListener { if (drafts["status"] == now) drafts.remove("status") }
    }

    /** The new-session question on screen: null for none, "" while choosing a folder, else the folder. It comes back after the phone is turned. */
    private var asking: String? = null
    private var question: Dialog? = null
    private var waiting = ""

    private fun ask(where: String, title: String, message: String, all: List<Choice>, f: EditText) {
        question?.dismiss()
        asking = where
        question = sheet(title, message, all, f).apply { setOnDismissListener { if (question === this) { question = null; asking = null } } }
    }

    /** Typed words outlive the question: a stray tap outside must not cost them. */
    private fun kept(f: EditText, name: String) = f.apply { setText(drafts[name] ?: ""); setSelection(length()); typed { drafts[name] = it } }

    private fun folders() = when {
        store.folders.isNotEmpty() -> ""
        System.currentTimeMillis() - listedAt < 30_000 -> "Đang lấy danh sách thư mục từ máy tính…"
        else -> "Máy tính chưa gửi danh sách thư mục. Bạn gõ đường dẫn bên dưới cũng được."
    }

    private fun pickFolder() {
        if (asking == null && store.folders.isEmpty() && System.currentTimeMillis() - listedAt > 30_000) sessions()
        waiting = folders()
        val f = kept(field(if (waiting.isEmpty()) "Hoặc gõ đường dẫn, ví dụ D:\\du-an" else "Ví dụ D:\\du-an"), "path")
        val typed = Choice("Dùng đường dẫn vừa gõ") { f.text.toString().trim().let { if (it.isEmpty()) toast("Bạn chưa gõ đường dẫn") else firstPrompt(it) } }
        ask("", "Mở phiên Claude ở đâu?", waiting, store.folders.map { Choice(it) { firstPrompt(it) } } + typed, f)
    }

    private fun firstPrompt(folder: String) {
        val f = kept(field("Bạn muốn Claude làm gì?", 4), "new")
        ask(folder, folder, "Claude tự đọc, sửa file và chạy lệnh trong thư mục này, không hỏi bạn từng bước, trừ khi bạn đã đặt hạn chế trên máy tính.", listOf(Choice("Chạy", main = true) {
            val words = f.text.toString().trim()
            if (words.isEmpty()) return@Choice toast("Bạn chưa nhắn gì cho Claude")
            drafts.remove("new"); drafts.remove("path")
            val sid = store.newId()
            own.edit().putString("new:$sid", folder).apply()
            loader.post { store.addSession(sid, Pages.flat(words).take(60), folder, live = false, forked = false, busy = true, pos = -1) }
            keep(); box = "session:$sid"; arrive()
            say(words)
        }), f)
    }

    @SuppressLint("BatteryLife")
    private fun battery() {
        if (getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)) toast("App đã được phép chạy nền")
        else runCatching { startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))) }
    }

    private fun scan() = IntentIntegrator(this).setDesiredBarcodeFormats(IntentIntegrator.QR_CODE)
        .setPrompt("Đưa mã QR trên máy tính vào khung").setBeepEnabled(false).setOrientationLocked(false).initiateScan()

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        val words = IntentIntegrator.parseActivityResult(request, result, data)?.contents ?: return
        if (!store.pair(words)) return toast("Mã này không phải mã ghép DeskDive")
        LinkService.start(this, again = true)
        send(JSONObject().put("type", "hello"))
        ready()
        ping()
        battery()
        arrive()
    }

    /** A long press on any text. */
    internal fun grab(s: String) = sheet("Chép", if (s.length > 160) s.take(160) + "…" else s, listOf(Choice("Chép hết", main = true) { copy(s) },
        Choice("Chọn chữ") { sheet("Chọn chữ", "Nhấn giữ vào chữ rồi kéo.", listOf(), words(s, 16f).apply { setTextIsSelectable(true) }) }))

    internal fun copy(s: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("DeskDive", s))
        // Android 13 shows its own note.
        if (Build.VERSION.SDK_INT < 33) toast("Đã chép")
    }

    companion object {
        /** The box on screen now, "" for a list, null when the app is in the background. */
        @Volatile var showing: String? = null
        /** Outlives a screen, so what was tapped still leaves after the phone is turned. */
        internal var net: Executor = Executors.newSingleThreadExecutor()
        /** When each session's log was last asked for. */
        internal val logged = java.util.concurrent.ConcurrentHashMap<String, Long>()
    }
}
