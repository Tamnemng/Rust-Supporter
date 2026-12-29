package vn.deskdive.phone

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import org.json.JSONObject
import java.io.IOException
import kotlin.concurrent.thread

/**
 * Shows news in the shade and sends what the owner does there. Each box has one notification, drawn from the store,
 * under the tag and id that the screens cancel when the box is opened.
 */
class Notifier(private val c: Context) {
    private val store = Store.get(c)
    private val notes = c.getSystemService(NotificationManager::class.java)

    fun channels() {
        fun channel(id: String, name: String, level: Int) = notes.createNotificationChannel(
            NotificationChannel(id, name, level).apply { lockscreenVisibility = Notification.VISIBILITY_PRIVATE })
        channel("agenda", "Lịch hẹn", NotificationManager.IMPORTANCE_HIGH)
        channel("ask", "Cần bạn quyết", NotificationManager.IMPORTANCE_HIGH)
        channel("done", "Việc xong, có trả lời", NotificationManager.IMPORTANCE_DEFAULT)
        channel("chat", "Tin nhắn Slack", NotificationManager.IMPORTANCE_DEFAULT)
        channel("info", "Trợ lý đã tự làm, để biết", NotificationManager.IMPORTANCE_LOW)
        channel("link", "Giữ kết nối", NotificationManager.IMPORTANCE_MIN)
    }

    /** Shows what is due, the loudest first. Only one of them rings. */
    fun flush(quiet: Boolean = false) {
        if (store.agenda.dirty) Bells(c).run()
        if (store.agenda.free) MainActivity.net.execute { store.agendaResend() }
        synchronized(Notifier) { boxes(quiet) }
    }

    private fun boxes(quiet: Boolean) {
        var rang = quiet
        val fresh = mutableSetOf<String>()
        for ((box, channel) in store.due().sortedBy { rank(it.second) }) {
            // One that cannot be drawn must not hold back the others.
            if (MainActivity.showing != box) runCatching {
                if (channel == AGAIN) {
                    if (notes.activeNotifications.any { it.id == ID && it.tag == box }) fresh += show(box, "info", true)
                    return@runCatching
                }
                fresh += show(box, channel, rang)
                rang = true
            }
            store.shown(box)
        }
        tidy(fresh)
    }

    /** Takes away what was settled elsewhere, and keeps one heading for each kind that has several. */
    private fun tidy(fresh: Set<String> = setOf(), gone: String? = null) {
        val on = notes.activeNotifications.filter { it.id == ID && it.tag != gone }.toMutableList()
        on.removeAll { n -> settled(n.tag, n.notification.channelId, n.notification.extras.getBoolean("card")).also { if (it) notes.cancel(n.tag, ID) } }
        for (channel in CHANNELS) {
            val n = on.count { it.notification.channelId == channel }
            val there = notes.activeNotifications.any { it.id == GROUP && it.tag == channel }
            if (n > 1 && !there) notes.notify(channel, GROUP, base(channel, null, true).setContentTitle(PUBLIC[channel]).setGroupSummary(true).build())
            // Android removes what is left of a group together with its heading, so that goes last.
            if (n == 0 && channel !in fresh && there) notes.cancel(channel, GROUP)
        }
    }

    private fun settled(box: String, channel: String, card: Boolean): Boolean {
        val name = box.substringAfter(':', "")
        // `card` says here that this phone knew the appointment.
        if (box.startsWith("event:")) return card && Spot.of(box).let { s -> store.agenda.event(s.id).let { it == null || it.isDone(s.time) || s.time !in it.starts(s.time - Event.DAY, s.time + Event.DAY) } }
        if (box.startsWith("task:")) return store.task(name.toInt()).let { it != null && (card && !it.waits || channel == "info" && !it.open) }
        if (box.startsWith("chat:")) return store.chats(name).firstOrNull().let { it != null && (channel == "chat" && it.unread == 0 || it.last?.how == "me") }
        return false
    }

    private fun base(channel: String, box: String?, silent: Boolean) = NotificationCompat.Builder(c, channel)
        .setSmallIcon(R.drawable.mark).setGroup(channel).setSilent(silent).setAutoCancel(true).setContentIntent(open(box))
        .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        .setPublicVersion(NotificationCompat.Builder(c, channel).setSmallIcon(R.drawable.mark).setContentTitle("DeskDive").setContentText(PUBLIC[channel]).build())

    /** `word` is what happened to the owner's last tap; `sent` hides the buttons until the computer answers; `again` offers to resend. */
    private fun show(box: String, channel: String, silent: Boolean, word: String? = null, sent: Boolean = false, again: Pair<String, JSONObject>? = null): String {
        val name = box.substringAfter(':', "")
        val t = if (box.startsWith("task:")) store.task(name.toInt()) else null
        // Progress notes about a card that waits must not make its notification less important.
        val own = if (t?.waits == true) level(store, t.json) else null
        val note = word ?: store.messages(box, 1).firstOrNull()?.takeIf { it.how == "fail" && !box.startsWith("chat:") }?.let { "⚠️ Chưa gửi được: ${it.why}" }
        val used = listOfNotNull(channel, own).minByOrNull(CHANNELS::indexOf)!!
        val b = base(used, box, silent)
        when {
            t?.waits == true -> card(b, box, t, note, sent)
            box.startsWith("chat:") -> chat(b.setSubText(note), box, name)
            else -> {
                b.setContentTitle(when {
                    t != null -> t.json.optString("title")
                    box.startsWith("session:") -> "Claude · " + (store.session(name)?.name ?: "phiên mới")
                    else -> "Trợ lý"
                })
                val news = store.messages(box, 10).takeLastWhile { it.how == "note" || it.how == "claude" }.takeLast(3).map { it.text }
                val last = news.lastOrNull() ?: ""
                val all = news.joinToString("\n\n").takeIf { it.length <= 900 } ?: last.take(900)
                words(b, note ?: last, note ?: all)
                if (again == null) b.addAction(reply(box, "Nhắn tiếp"))
            }
        }
        if (again != null) b.addAction(button(box, "Gửi lại", again.second, again.first))
        notes.notify(box, ID, b.build())
        return used
    }

    private fun words(b: NotificationCompat.Builder, short: String, long: String) =
        b.setContentText(short.replace('\n', ' ')).setStyle(NotificationCompat.BigTextStyle().bigText(long))

    private fun chat(b: NotificationCompat.Builder, box: String, name: String) {
        val chat = store.chats(name).firstOrNull()
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName("Bạn").build())
        // Same rule as is_direct on the computer, which has the last word.
        val direct = chat?.direct == true && '#' !in name && (name.any(Char::isWhitespace) || name.lowercase() != name)
        if (!direct) style.setConversationTitle(name).setGroupConversation(true)
        val rows = store.messages(box, 5)
        for (m in rows) {
            val from = if (direct || m.how != "in") null else Regex("^([^\n:]{1,50}): ").find(m.text)
            val text = when (m.how) { "wait" -> "${m.text}\n(đang gửi)"; "auto" -> "${m.text}\n(tự trả lời)"; "fail" -> "${m.text}\n⚠ ${m.why}"; else -> m.text }
            style.addMessage(text.removePrefix(from?.value ?: ""), m.at, if (m.how == "in") Person.Builder().setName(from?.groupValues?.get(1) ?: name).build() else null as Person?)
        }
        b.setContentTitle(name).setContentText(rows.lastOrNull()?.text).setStyle(style).setCategory(NotificationCompat.CATEGORY_MESSAGE)
        if (direct) b.addAction(reply(box, "Trả lời"))
    }

    /** A tap approves or sends exactly what the card says, so those buttons are there only when all of it can be read here. */
    private fun card(b: NotificationCompat.Builder, box: String, t: Task, note: String?, sent: Boolean) {
        val j = t.json
        b.setContentTitle("${j.optString("heading")} · ${j.optString("from")}").extras.putBoolean("card", true)
        val copy = j.optString("copy")
        val (text, file, trouble) = Pages.tail(j.optString("body"), copy)
        // The file leaves the computer too, so it is part of what is agreed to.
        val along = if (file.isEmpty()) "" else "\n\nKÈM FILE\n$file"
        val body = text + along
        val news = note ?: store.messages(box, 1).firstOrNull { it.how == "note" && it.at > t.at - 3000 }?.text
            ?: trouble.takeIf { it.isNotEmpty() }?.let { "⚠️ Lần gửi trước chưa được: $it" }
        val top = news?.let { it.take(160) + "\n\n" } ?: ""
        // The computer puts the text to send last, under a line that names who gets it.
        val sending = if (copy.isNotEmpty() && text.endsWith(copy)) text.removeSuffix(copy).trimEnd().substringAfterLast("\n\n") + "\n" + copy + along else null
        val buttons = j.optJSONArray("buttons")?.let { a -> (0 until a.length()).associate { a.getJSONArray(it).run { getString(0) to getString(1) } } } ?: mapOf()
        val approve = "approve" in buttons && fits(top + body)
        val calendar = "calendar" in buttons && fits(top + body)
        val send = "send" in buttons && sending != null && (approve || fits(top + sending))
        val long = top + if (send && !approve) sending + "\n\n" + body.removeSuffix(sending!!) else body
        words(b, news ?: if (send) "Sẽ gửi: $copy" else j.optString("title"), long.trim())
        if (sent) return
        fun act(action: String) = button(box, buttons[action]!!, JSONObject().put("id", store.newId()).put("type", "action").put("task", t.id).put("rev", j.optInt("rev")).put("action", action))
        // A step on the computer that waits: agreed to only where all of it can be read.
        val allow = buttons.keys.firstOrNull { it.startsWith("allow:") }
        if (allow != null) {
            if (fits(body)) b.addAction(act(allow)) else b.addAction(NotificationCompat.Action(0, "Mở app để xem", open(box)))
            buttons.keys.firstOrNull { it.startsWith("deny:") }?.let { b.addAction(act(it)) }
            return
        }
        val hidden = "push" in buttons || "approve" in buttons && !approve || "send" in buttons && !send || "calendar" in buttons && !calendar
        val first = listOfNotNull(
            if (hidden) NotificationCompat.Action(0, "Mở app để xem", open(box)) else null,
            if (approve) act("approve") else null,
            if (send) act("send") else null,
            if (calendar) act("calendar") else null,
        ).take(3)
        first.forEach(b::addAction)
        // Android shows three buttons at most.
        if (first.size < 2 && "close" in buttons) b.addAction(act("close"))
        if (first.size < 3) b.addAction(reply(box, "Nhắn thêm"))
    }

    /** Eight lines are visible above the buttons; one is spared for phones with narrow shades. */
    private fun fits(s: String): Boolean {
        val line = (32 / c.resources.configuration.fontScale).toInt()
        return s.trim().lines().sumOf { maxOf(1, (it.length + line - 1) / line) } <= 7
    }

    /** A reminder. `word` says why a tap did nothing. */
    fun bell(b: Bell, now: Long, word: String? = null) = synchronized(Notifier) {
        val box = "event:${b.id}:${b.time}"
        // Shown under the id it had before the computer gave it one.
        notes.activeNotifications.filter { it.id == ID && it.tag != box && it.tag.orEmpty().startsWith("event:-") && Spot.of(it.tag).let { s -> s.time == b.time && store.agenda.resolve(s.id) == b.id } }.forEach { notes.cancel(it.tag, ID) }
        val (short, long) = told(b, now)
        val n = base("agenda", box, word != null).setCategory(NotificationCompat.CATEGORY_REMINDER).setContentTitle((b.event?.title ?: b.title).take(200).ifBlank { "Lịch hẹn" })
        n.extras.putBoolean("card", b.event != null)
        words(n, word ?: short, listOfNotNull(word, long).joinToString("\n"))
        fun act(label: String, what: String) = NotificationCompat.Action.Builder(0, label, PendingIntent.getBroadcast(c, 0, Intent(c, BellReceiver::class.java).setAction(what)
            .setData(Uri.fromParts("bell", box, null)).putExtra("box", box), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        if (b.event?.todo == true) n.addAction(act("Xong", BellReceiver.DONE).setAuthenticationRequired(true).build())
        if (b.event != null) n.addAction(act("Nhắc lại 10 phút", BellReceiver.LATER).build())
        notes.notify(box, ID, n.build())
        tidy(setOf("agenda"))
    }

    private fun open(box: String?): PendingIntent = PendingIntent.getActivity(
        c, 0, Intent(c, MainActivity::class.java).setData(Uri.fromParts("box", box ?: "", null)).putExtra("box", box),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun action(box: String, label: String, json: JSONObject, flag: Int, name: String = label): NotificationCompat.Action.Builder {
        val i = Intent(c, ActionReceiver::class.java).setData(Uri.fromParts("act", "$box/$label", null))
            .putExtra("box", box).putExtra("label", name).putExtra("json", json.toString())
        return NotificationCompat.Action.Builder(0, label, PendingIntent.getBroadcast(c, 0, i, flag or PendingIntent.FLAG_UPDATE_CURRENT))
            .setAuthenticationRequired(true)
    }

    /** `name` is what the choice is called in the conversation, which "Gửi lại" does not change. */
    private fun button(box: String, label: String, json: JSONObject, name: String = label) = action(box, label, json, PendingIntent.FLAG_IMMUTABLE, name).build()

    /** The typed words go into the same messages that the screens send. */
    private fun reply(box: String, label: String): NotificationCompat.Action {
        return action(box, label, Store.words(box, ""), if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            .addRemoteInput(RemoteInput.Builder("text").setLabel(label).build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY).setShowsUserInterface(false).build()
    }

    /** Shows a notification again as it was, with a word about why nothing was done. */
    fun refuse(box: String, why: String) { synchronized(Notifier) { show(box, "ask", true, why) } }

    /** The computer has not answered a choice. Said once, unless the owner is looking at it. */
    private fun unheard(id: Int) {
        val t = store.task(id) ?: return
        if (MainActivity.showing != "task:$id" && store.tap(t)?.stage == Tap.Stage.SILENT) synchronized(Notifier) { show("task:$id", "ask", false, "⚠️ ${Pages.UNHEARD}") }
    }

    /** Blocking. Sends one tap or reply, and says so in the shade when it did not get out. */
    fun act(box: String, label: String, json: JSONObject) {
        val words = json.optString("text")
        val push = words.lowercase().trim { !it.isLetter() }
        if (box.startsWith("task:") && (push == "push" || push == "push đi")) return refuse(box, "Push cần bạn xác nhận: chạm để mở app rồi bấm Push.")
        store.mine(box, words.ifEmpty { Pages.PICK + label }, json)
        val said = words.ifEmpty { label }.replace('\n', ' ').take(80)
        synchronized(Notifier) { show(box, "info", true, "Đang chuyển \"$said\" tới máy tính…", sent = true) }
        val error = runCatching { store.send(json) }.exceptionOrNull()
        synchronized(Notifier) {
            if (error != null) {
                val why = error.message.takeIf { error.javaClass == IOException::class.java } ?: "không có mạng"
                store.apply(JSONObject().put("type", "fail").put("cid", json.getString("id")).put("error", why).put("local", true))
                show(box, "ask", false, "⚠️ Chưa gửi được \"$said\": $why", sent = true, again = label to json)
                return
            }
            if (json.has("rev")) later(c, json.getInt("task"), json.optString("action"))
            if (store.task(box.removePrefix("task:").toIntOrNull() ?: 0)?.waits == true) {
                show(box, "info", true, "Đã chuyển \"$said\", chờ máy tính làm.", sent = true)
            } else if (!box.startsWith("chat:")) {
                clear(c, box)
            }
            // A chat stays, marked as being sent, until the computer has typed it into Slack.
        }
    }

    companion object {
        const val ID = 100
        /** The computer's answer to a message that was taken back. */
        const val CANCELLED = "đã huỷ"
        private const val GROUP = 101
        /** The loudest first. */
        val CHANNELS = listOf("agenda", "ask", "done", "chat", "info")
        /** Not a channel: what is in the shade is drawn anew, and nothing is added. */
        private const val AGAIN = "again"
        fun rank(channel: String) = CHANNELS.indexOf(channel).let { if (it < 0) CHANNELS.size else it }
        private val PUBLIC = mapOf("agenda" to "Đến giờ một lịch hẹn", "ask" to "Có việc cần bạn quyết", "done" to "Có việc đã xong", "chat" to "Có tin nhắn mới", "info" to "Trợ lý vừa làm vài việc")

        /** Looks again when an answer is overdue. */
        fun later(c: Context, task: Int, action: String) {
            Handler(Looper.getMainLooper()).postDelayed({ thread { Notifier(c).unheard(task) } }, Store.silence(action) + 1000)
        }

        /** For a box the owner has opened. */
        fun clear(c: Context, box: String) {
            c.getSystemService(NotificationManager::class.java).cancel(box, ID)
            Notifier(c).tidy(gone = box)
        }

        fun box(m: JSONObject) = when (m.optString("type")) {
            "msg" -> "chat:${m.optString("chat")}"
            // An edited answer stands in its task.
            "fail" -> m.optString("box").ifEmpty { "chat:${m.optString("chat")}" }
            "session_msg" -> "session:${m.optString("sid")}"
            else -> m.optInt("task").let { if (it > 0) "task:$it" else "assistant" }
        }

        /** The channel for one piece of news, null when it needs none. */
        fun level(store: Store, m: JSONObject): String? {
            val text = m.optString("text")
            return when (m.optString("type")) {
                // Where the assistant answers by itself, it asks with a card when it needs the owner.
                "msg" -> if (m.optString("thread").let { it.isNotEmpty() && MainActivity.showing == "thread:$it" }) null else if (m.optString("how") == "auto" || store.chats(m.optString("chat")).firstOrNull()?.auto == true) "info" else "chat"
                "fail" -> if (CANCELLED in m.optString("error")) null else "ask"
                "card" -> when {
                    m.optBoolean("again") -> AGAIN
                    m.optString("status") == "fixed" -> "done"
                    m.optString("status") !in listOf("waiting", "asking") -> null
                    else -> if (m.optString("kind") == "fyi") "info" else "ask"
                }
                "session_msg" -> if (m.optString("how") == "claude" || text.startsWith("⚠")) "done" else "info"
                "text" -> when {
                    m.optBoolean("quiet") || text.startsWith("👌") -> "info"
                    text.startsWith("⏰") || text.startsWith("⚠") -> "ask"
                    else -> "done"
                }
                else -> null
            }
        }
    }
}

/** Buttons and replies in the shade. */
class ActionReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val box = i.getStringExtra("box") ?: return
        val json = JSONObject(i.getStringExtra("json") ?: return)
        RemoteInput.getResultsFromIntent(i)?.getCharSequence("text")?.toString()?.trim()?.let { json.put("text", it) }
        val notifier = Notifier(c)
        // From Android 12 the system asks for the unlock itself.
        val locked = Build.VERSION.SDK_INT < 31 && c.getSystemService(KeyguardManager::class.java).isDeviceLocked
        val empty = json.optString("type") != "action" && json.optString("text").isEmpty()
        val done = goAsync()
        thread {
            try {
                if (locked) notifier.refuse(box, "🔒 Mở khoá điện thoại rồi bấm lại.")
                else if (empty) notifier.refuse(box, "Bạn chưa gõ gì.")
                else notifier.act(box, i.getStringExtra("label") ?: "", json)
            } finally {
                done?.finish()
            }
        }
    }
}
