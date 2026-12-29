package vn.deskdive.phone

import android.app.AlarmManager
import android.app.KeyguardManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.PowerManager
import org.json.JSONObject
import java.time.LocalDate
import java.time.temporal.ChronoUnit

/** One occurrence as a box of its own: "event:<id>:<start in ms, 0 without a time>". */
internal class Spot(val id: Int, val time: Long) {
    companion object {
        fun of(box: String) = box.split(':').let { Spot(it.getOrNull(1)?.toIntOrNull() ?: 0, it.getOrNull(2)?.toLongOrNull() ?: 0) }
    }
}

/**
 * Rings the calendar from this phone alone. Only the next moment is set with the system; when it comes, whatever is due
 * rings and the one after it is set. So it does not matter how many there are, or how often this runs.
 */
class Bells(private val c: Context) {
    private val agenda = Store.get(c).agenda
    private val alarms = c.getSystemService(AlarmManager::class.java)

    fun run(now: Long = System.currentTimeMillis()) = synchronized(Bells) {
        agenda.dirty = false
        val (ring, gone) = agenda.ringing(now)
        if (ring.isNotEmpty()) Notifier(c).channels()
        // Noted only once it is in the shade: better twice, should the phone die in between, than never.
        ring.forEach { b -> runCatching { Notifier(c).bell(b, now) }; agenda.rang(b) }
        gone.forEach(agenda::rang)
        agenda.tidy(now)
        set(agenda.next(now))
    }

    private fun set(at: Long?) {
        val ring = PendingIntent.getBroadcast(c, 0, Intent(c, BellReceiver::class.java).setAction(BellReceiver.RING), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        if (at == null) return alarms.cancel(ring)
        val exact = Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()
        when {
            !exact -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
            // Before Android 12 a sleeping phone lets an app that is not exempt wake it only once in nine minutes, and the link uses that up.
            Build.VERSION.SDK_INT < 31 && !c.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(c.packageName) -> alarms.setAlarmClock(AlarmManager.AlarmClockInfo(at, null), ring)
            else -> alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
        }
    }

    internal companion object
}

/** The alarm, everything after which it has to be set again, and the buttons of a reminder. */
class BellReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val s = i.getStringExtra("box")?.let(Spot::of)
        val store = Store.get(c)
        val now = System.currentTimeMillis()
        when (i.action) {
            DONE -> {
                val e = store.agenda.event(s!!.id)
                // From Android 12 the system asks for the unlock itself.
                if (Build.VERSION.SDK_INT < 31 && c.getSystemService(KeyguardManager::class.java).isDeviceLocked)
                    return Notifier(c).bell(Bell(s.id, s.time, 0, now, e), now, "🔒 Mở khoá điện thoại rồi bấm lại.")
                if (e != null) store.agenda.change(tick(e, s.time, true))
                Notifier.clear(c, i.getStringExtra("box")!!)
                if (store.online) MainActivity.net.execute { store.agendaResend() }
            }
            LATER -> { store.agenda.later(s!!.id, s.time); Notifier.clear(c, i.getStringExtra("box")!!) }
        }
        Bells(c).run()
    }

    companion object {
        const val RING = "vn.deskdive.phone.RING"
        const val DONE = "vn.deskdive.phone.DONE"
        const val LATER = "vn.deskdive.phone.LATER"
    }
}

internal fun tick(e: Event, time: Long, on: Boolean): JSONObject = JSONObject().put("type", "event_done").put("event", e.id).put("day", e.key(time)).put("on", on)

// ---- the calendar in words ----

private val NAMES = listOf("Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật")
internal fun two(n: Int) = n.toString().padStart(2, '0')
internal fun short(d: LocalDate) = "${two(d.dayOfMonth)}/${two(d.monthValue)}"
/** "Thứ Hai 28/12", with the year when it is far away. */
internal fun named(d: LocalDate, today: LocalDate) = "${NAMES[d.dayOfWeek.value - 1]} ${short(d)}" + if (Math.abs(ChronoUnit.DAYS.between(today, d)) > 300) "/${d.year}" else ""
internal fun near(d: LocalDate, today: LocalDate) = when (d) { today -> "Hôm nay"; today.plusDays(1) -> "Mai"; today.minusDays(1) -> "Hôm qua"; else -> named(d, today) }
internal fun clock(ms: Long) = local(ms).run { "${two(hour)}:${two(minute)}" }

/** "15:00–16:00", "cả ngày", "23:00–01:00 hôm sau" */
internal fun hours(e: Event, t: Long): String {
    val days = ChronoUnit.DAYS.between(e.shown(t), local(e.ends(t) - 1).toLocalDate())
    return when {
        e.allDay -> if (days > 0) "cả ngày, tới hết ${short(e.shown(t).plusDays(days))}" else "cả ngày"
        e.span == 0L -> clock(t)
        else -> "${clock(t)}–${clock(e.ends(t))}" + local(e.ends(t)).toLocalDate().let { d -> if (d == e.shown(t)) "" else if (d == e.shown(t).plusDays(1)) " hôm sau" else " ngày ${short(d)}" }
    }
}

internal fun before(n: Long) = when {
    n == 0L -> "đúng giờ"
    n % 1440 == 0L -> "trước ${n / 1440} ngày"
    n % 60 == 0L -> "trước ${n / 60} giờ"
    else -> "trước $n phút"
}

internal fun repeats(e: Event) = when (e.repeat) { "daily" -> "hằng ngày"; "weekdays" -> "ngày làm việc"; "weekly" -> "hằng tuần"; "monthly" -> "hằng tháng"; "yearly" -> "hằng năm"; else -> "" }

/** One line for the shade, and all of it. One that comes late says when it should have come. */
internal fun told(b: Bell, now: Long): Pair<String, String> {
    val today = local(now).toLocalDate()
    fun late(at: Long) = if (now - at < 3 * Event.MINUTE) "" else "Nhắc trễ, đáng lẽ lúc ${clock(at)}" + local(at).toLocalDate().let { if (it == today) "" else " ngày ${short(it)}" }
    val e = b.event ?: return (b.text + late(b.at).let { if (it.isEmpty()) "" else " · $it" }).let { it to it }
    val left = (b.time - now + 59_999) / Event.MINUTE
    val day = e.shown(b.time)
    val time = when {
        e.allDay -> "${near(day, today)}, ${hours(e, b.time)}"
        left <= 0 && day == today -> (if (e.todo) "Đến giờ: " else "Bắt đầu lúc ") + hours(e, b.time)
        day != today -> "${near(day, today)}, ${hours(e, b.time)}"
        else -> "${hours(e, b.time)}, còn " + if (left < 60) "$left phút" else "${left / 60} giờ" + if (left % 60 > 0) " ${left % 60} phút" else ""
    }
    val first = listOf(time, late(b.at).takeIf { b.before != Agenda.AGAIN }.orEmpty()).filter(String::isNotEmpty)
    return (first + Pages.flat(e.place)).filter(String::isNotEmpty).joinToString(" · ") to
        (first + listOf("Ở: " to e.place, "Với: " to e.people, "" to e.note).filter { it.second.isNotBlank() }.map { it.first + it.second.trim().take(400) }).joinToString("\n")
}

