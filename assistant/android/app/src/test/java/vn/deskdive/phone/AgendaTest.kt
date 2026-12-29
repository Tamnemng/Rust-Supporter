package vn.deskdive.phone

import android.app.AlarmManager
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAlarmManager
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration
import java.time.LocalDate
import java.time.LocalDateTime
import java.util.TimeZone

/** The calendar without its screens: what is kept, what leaves, what rings. It is Monday 1 March 2027, 14:00 in Vietnam. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 35], instrumentedPackages = ["vn.deskdive.phone"])
class AgendaTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val notes get() = app.getSystemService(NotificationManager::class.java)
    private val alarms get() = shadowOf(app.getSystemService(AlarmManager::class.java))
    private val relay = FakeRelay()
    private val key = Key(ByteArray(32) { 7 })
    private lateinit var store: Store
    private val agenda get() = store.agenda
    private val zone = TimeZone.getDefault()
    private val today = LocalDate.of(2027, 3, 1)

    @Before fun start() {
        TimeZone.setDefault(TimeZone.getTimeZone("Asia/Ho_Chi_Minh"))
        fresh()
        clock("2027-03-01 14:00")
        store = Store.get(app)
        store.pair(CODE)
        net(true)
    }
    @After fun end() { relay.close(); TimeZone.setDefault(zone); fresh() }

    private fun now() = android.os.SystemClock.uptimeMillis()
    private fun at(s: String) = wall(s)!!.ms()
    private fun clock(s: String) = ShadowSystemClock.advanceBy(Duration.ofMillis(at(s) - android.os.SystemClock.uptimeMillis()))
    private fun net(on: Boolean) = app.getSharedPreferences("link", 0).edit().putString("relay", if (on) relay.url else "http://127.0.0.1:1").commit()
    private fun sent() = relay.posts.map { JSONObject(key.open(Key.TO_PC, it)!!) }
    private fun killed() { store.close(); fresh(); store = Store.get(app) }

    private fun item(id: Int, title: String, start: String, minutes: Int = 60, vararg p: Pair<String, Any>) = J("event" to id, "rev" to 1, "kind" to "event", "title" to title, "place" to "", "people" to "", "note" to "",
        "start" to start, "end" to if (minutes > 0) wall(wall(start)!!.plusMinutes(minutes.toLong())) else "", "all_day" to false, "remind" to JSONArray(listOf(15, 0)), "repeat" to "", "until" to "", "length" to minutes,
        "done" to JSONArray(), "times" to JSONArray(if (start.isEmpty()) listOf<Long>() else listOf(at(start))), "made" to "", "set" to 0, *p)
    private fun agenda(vararg i: JSONObject, cid: String = "", at: Long = now()) = J("type" to "agenda", "at" to at, "items" to JSONArray(i.toList())).apply { if (cid.isNotEmpty()) put("cid", cid) }
    private var n = 0
    private fun arrive(j: JSONObject) { key.seal(Key.TO_PHONE, j.toString()).forEach { store.receive(key, "a${n++}", it) }; Notifier(app).flush() }
    private fun save(title: String, start: String, id: Int = 0, vararg p: Pair<String, Any>) = agenda.change(J("type" to "event_save", "event" to id, "rev" to (agenda.event(id)?.rev ?: 0), "kind" to "event", "title" to title, "place" to "", "people" to "", "note" to "",
        "start" to start, "end" to "", "all_day" to false, "remind" to JSONArray(listOf(15, 0)), "repeat" to "", "until" to "", *p))
    private fun drop(id: Int, day: String = "") = agenda.change(J("type" to "event_drop", "event" to id, "day" to day))
    private fun titles() = agenda.items().map { it.title }
    private fun shown() = notes.activeNotifications.filter { it.id == Notifier.ID && it.tag.startsWith("event:") }
    private fun text(n: Notification) = n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT).toString()
    /** The next alarm that is the calendar's, not the link's. */
    private fun alarm(): ShadowAlarmManager.ScheduledAlarm? = alarms.scheduledAlarms.singleOrNull { shadowOf(it.operation).savedIntent.action == BellReceiver.RING }
    private fun ring(s: String) { clock(s); BellReceiver().onReceive(app, Intent(BellReceiver.RING)) }
    private fun press(box: String, what: String) = BellReceiver().onReceive(app, Intent(what).putExtra("box", box))
    private fun wake(action: String) = BellReceiver().onReceive(app, Intent(action))

    // ---- what the computer says ----

    @Test fun theNewestListWins() {
        arrive(agenda(item(1, "Một", "2027-03-02 09:00"), item(2, "Hai", "2027-03-02 10:00"), at = now()))
        arrive(agenda(item(1, "Cũ", "2027-03-02 09:00"), at = now() - 5000))
        assertEquals(listOf("Một", "Hai"), titles())
        arrive(agenda(item(1, "Một", "2027-03-02 09:00"), at = now()))
        assertEquals(listOf("Một"), titles())
        arrive(agenda(item(1, "Một", "2027-03-02 09:00"), at = now())) // twice
        arrive(J("type" to "batch", "old" to true, "items" to JSONArray(listOf(agenda(item(3, "Trong gói", "2027-03-02 09:00"), at = now() + 1)))))
        assertEquals(listOf("Trong gói"), titles())
        assertEquals(0, shown().size)
        // The computer's clock was a year ahead once. Put right, it is heard again.
        arrive(agenda(item(4, "Năm sau", "2027-03-02 09:00"), at = now() + 365 * Event.DAY))
        arrive(agenda(item(5, "Bây giờ", "2027-03-02 09:00"), at = now()))
        assertEquals(listOf("Bây giờ"), titles())
    }

    @Test fun brokenItemsLoseNothingElse() {
        arrive(agenda(item(1, "Tốt", "2027-03-02 09:00"), J("event" to 2, "times" to "x", "remind" to JSONArray(listOf("a"))), J("title" to "không có số"), at = now()))
        assertTrue("Tốt" in titles())
        arrive(J("type" to "agenda", "at" to now() + 1))
        assertTrue("Tốt" in titles())
    }

    @Test fun occurrencesFollowTheComputersRules() {
        fun days(start: String, repeat: String, from: String, to: String, until: String = "") =
            Event(1, item(1, "x", start, 60, "repeat" to repeat, "until" to until, "times" to JSONArray()), Event.Wait.HERE, LocalDate.MIN).starts(at("$from 00:00"), at("$to 00:00")).map { wall(local(it)).take(10).drop(5) }
        assertEquals(listOf("01-31", "02-28", "03-31", "04-30"), days("2027-01-31 09:00", "monthly", "2027-01-01", "2027-05-01"))
        assertEquals(listOf("03-05", "03-08", "03-09"), days("2027-03-05 09:00", "weekdays", "2027-03-01", "2027-03-10"))
        assertEquals(listOf("03-08", "03-09"), days("2027-03-06 09:00", "weekdays", "2027-03-01", "2027-03-10")) // begins on a Saturday
        assertEquals(listOf("03-03", "03-10"), days("2027-02-03 09:00", "weekly", "2027-03-01", "2027-03-31", "2027-03-16"))
        assertEquals(listOf("02-28"), days("2024-02-29 09:00", "yearly", "2027-01-01", "2027-12-31"))
        assertEquals(listOf("03-01", "03-02"), days("2027-03-01 09:00", "daily", "2027-02-01", "2027-03-03"))
        assertEquals(listOf<String>(), days("2027-03-01 09:00", "daily", "2027-02-01", "2027-03-01"))
        // After the days that the computer listed this phone goes on by itself, and none comes twice.
        val e = Event(1, item(1, "x", "2027-03-01 09:00", 60, "repeat" to "daily", "times" to JSONArray((0L..60).map { today.plusDays(it).atTime(9, 0).ms() })), Event.Wait.NONE, today.plusDays(60))
        assertEquals(91, e.starts(at("2027-03-01 00:00"), today.plusDays(91).ms()).also { assertEquals(it, it.distinct()) }.size)
    }

    @Test fun overlapsAreFound() {
        fun e(id: Int, s: String, m: Int, vararg p: Pair<String, Any>) = Event(id, item(id, "$id", s, m, *p), Event.Wait.NONE, LocalDate.MIN) to at(s)
        val all = listOf(e(1, "2027-03-02 09:00", 60), e(2, "2027-03-02 10:00", 30), e(3, "2027-03-02 09:30", 15), e(4, "2027-03-02 09:15", 60, "kind" to "todo"), e(5, "2027-03-02 00:00", 0, "all_day" to true),
            e(6, "2027-03-01 23:30", 60), e(7, "2027-03-02 00:15", 30), e(8, "2027-03-02 09:10", 0))
        val c = Agenda.clashes(all)
        assertEquals(setOf(1, 3, 6, 7), c.keys.map { it.first }.toSet()) // 1 and 2 only touch
        assertEquals(listOf(3), c[1 to at("2027-03-02 09:00")]!!.map { it.first.id })
    }

    // ---- what the owner does ----

    @Test fun aChangeShowsAtOnceAndWaits() {
        net(false)
        val id = save("Họp", "2027-03-02 15:00")
        assertTrue(id < 0)
        assertEquals(Event.Wait.HERE, agenda.event(id)!!.wait)
        store.agendaResend() // nobody there
        killed()
        assertEquals(listOf("Họp"), titles())
        arrive(agenda(item(1, "Khác", "2027-03-02 09:00")))
        assertEquals(listOf("Khác", "Họp"), titles())
        net(true)
        store.agendaResend(); store.agendaResend()
        val m = sent().single()
        assertEquals(listOf<Any>("event_save", 0, 0, "Họp"), listOf(m.getString("type"), m.getInt("event"), m.getInt("rev"), m.getString("title")))
        assertEquals(Event.Wait.SENT, agenda.event(id)!!.wait)
        arrive(agenda(item(1, "Khác", "2027-03-02 09:00"), item(2, "Họp", "2027-03-02 15:00", 0, "made" to m.getString("id")), cid = m.getString("id")))
        assertEquals(listOf("Khác", "Họp"), titles())
        assertEquals(0, agenda.waiting())
        assertEquals(2, agenda.event(id)!!.id) // an old notification still finds it
        assertEquals(Event.Wait.NONE, agenda.event(id)!!.wait)
    }

    @Test fun whatNeverLeftIsFoldedTogether() {
        val id = save("Họp", "2027-03-02 15:00")
        save("Họp lớn", "2027-03-02 16:00", id)
        agenda.change(tick(agenda.event(id)!!, at("2027-03-02 16:00"), true))
        agenda.change(tick(agenda.event(id)!!, at("2027-03-02 16:00"), false))
        store.agendaResend()
        assertEquals(listOf("Họp lớn"), sent().map { it.optString("title") }) // the tick waits for the id
        val gone = save("Nhầm", "2027-03-02 15:00")
        drop(gone)
        assertEquals(listOf("Họp lớn"), titles())
        store.agendaResend()
        assertEquals(1, sent().size)
        // Of an item the computer knows only the deletion is told.
        arrive(agenda(item(5, "Năm", "2027-03-02 09:00"), item(6, "Họp lớn", "2027-03-02 16:00", 0, "made" to sent()[0].getString("id"))))
        MainActivity.net.let { Outbox.fail() }
        save("Năm mới", "2027-03-02 09:00", 5); drop(5)
        store.agendaResend()
        assertEquals(listOf("event_save", "event_done", "event_drop"), sent().map { it.getString("type") })
        assertEquals(6, sent()[1].getInt("event"))
    }

    @Test fun aLaterChangeWaitsForTheFirst() {
        val id = save("Họp", "2027-03-02 15:00")
        store.agendaResend()
        val first = sent().single().getString("id")
        save("Họp dời", "2027-03-02 17:00", id)
        store.agendaResend()
        assertEquals(1, sent().size)
        assertEquals(listOf("Họp dời"), titles())
        killed()
        assertEquals(listOf("Họp dời"), titles())
        store.online = true
        arrive(agenda(item(9, "Họp", "2027-03-02 15:00", 0, "made" to first, "rev" to 4), cid = first))
        assertEquals(listOf("Họp dời"), titles())
        Outbox.fail() // sends by itself
        val m = sent()[1]
        assertEquals(listOf<Any>(9, 4, "Họp dời"), listOf(m.getInt("event"), m.getInt("rev"), m.getString("title")))
        drop(id) // the old number still works
        assertEquals(listOf<String>(), titles())
        arrive(agenda(item(9, "Họp dời", "2027-03-02 17:00", 0, "made" to first, "rev" to 5), cid = m.getString("id")))
        assertEquals(listOf<String>(), titles())
        Outbox.fail()
        assertEquals(listOf<Any>("event_drop", 9), sent()[2].let { listOf(it.getString("type"), it.getInt("event")) })
        arrive(agenda(cid = sent()[2].getString("id")))
        assertEquals(0, agenda.waiting())
    }

    @Test fun killedBetweenSaveAndSendItGoesOnce() {
        save("Họp", "2027-03-02 15:00")
        killed()
        store.agendaResend()
        killed()
        store.agendaResend()
        assertEquals(1, sent().size)
        // Without an answer it goes again, as the very same message.
        clock("2027-03-01 14:02")
        store.agendaResend()
        assertEquals(2, sent().size)
        assertEquals("${sent()[0]}", "${sent()[1]}")
    }

    @Test fun aLostAnswerDoesNotHoldItForever() {
        arrive(agenda(item(1, "Một", "2027-03-02 09:00"), item(2, "Hai", "2027-03-02 10:00"), item(3, "Ba", "2027-03-02 11:00", 0, "kind" to "todo")))
        drop(1); save("Hai mới", "2027-03-02 10:00", 2); agenda.change(tick(agenda.event(3)!!, at("2027-03-02 11:00"), true))
        store.agendaResend()
        assertEquals(3, sent().size)
        arrive(agenda(item(1, "Một", "2027-03-02 09:00"), item(2, "Hai", "2027-03-02 10:00"), item(3, "Ba", "2027-03-02 11:00", 0, "kind" to "todo"), at = now() + 1))
        assertEquals(3, agenda.waiting()) // in between: nothing of it is done yet
        assertEquals(listOf("Hai mới", "Ba"), titles())
        arrive(agenda(item(2, "Hai mới", "2027-03-02 10:00", 0), item(3, "Ba", "2027-03-02 11:00", 0, "kind" to "todo", "done" to JSONArray(listOf("2027-03-02"))), at = now() + 2))
        assertEquals(0, agenda.waiting())
    }

    @Test fun aRefusalPutsItBackAndSaysWhy() {
        arrive(agenda(item(1, "Một", "2027-03-02 09:00")))
        save("Một sửa", "2027-03-02 09:00", 1)
        store.agendaResend()
        arrive(J("type" to "agenda_fail", "cid" to sent()[0].getString("id"), "error" to "lịch vừa đổi trên máy tính"))
        assertEquals(listOf("Một"), titles())
        val says = "⚠️ Chưa sửa được lịch \"Một sửa\": lịch vừa đổi trên máy tính"
        assertEquals(says, store.messages("assistant").single().text)
        assertEquals(says, text(notes.activeNotifications.single { it.tag == "assistant" }.notification))
        // A new one that is refused takes what followed along.
        val id = save("Mới", "2027-03-02 09:00")
        store.agendaResend()
        save("Mới hơn", "2027-03-02 09:00", id)
        arrive(J("type" to "agenda_fail", "cid" to sent()[1].getString("id"), "error" to "đầy"))
        assertEquals(listOf("Một"), titles())
        assertEquals(0, agenda.waiting())
        arrive(J("type" to "agenda_fail", "cid" to "lạ", "error" to "x")) // unknown
        assertEquals(2, store.messages("assistant").size)
    }

    @Test fun oneDayOfARepeatedOne() {
        val times = JSONArray((0L..60).map { today.plusDays(it).atTime(9, 0).ms() })
        arrive(agenda(item(1, "Họp sáng", "2027-03-01 09:00", 15, "repeat" to "daily", "times" to times)))
        drop(1, "2027-03-02")
        fun there(d: String) = agenda.event(1)!!.starts(at("$d 00:00"), at("$d 23:59")).size
        assertEquals(listOf(1, 0, 1), listOf("2027-03-01", "2027-03-02", "2027-03-03").map(::there))
        agenda.change(tick(agenda.event(1)!!, at("2027-03-03 09:00"), true))
        save("Họp sáng ngắn", "2027-03-01 09:00", 1, "end" to "2027-03-01 09:10", "repeat" to "daily")
        assertEquals(listOf(0, 1), listOf("2027-03-02", "2027-03-03").map(::there))
        assertTrue(agenda.event(1)!!.isDone(at("2027-03-03 09:00")))
        assertFalse(agenda.event(1)!!.isDone(at("2027-03-04 09:00")))
        store.agendaResend()
        assertEquals("2027-03-02", sent().single().getString("day"))
        fun list(skip: Int) = agenda(item(1, "Họp sáng", "2027-03-01 09:00", 15, "repeat" to "daily", "times" to JSONArray((0L..60).filter { it.toInt() != skip }.map { today.plusDays(it).atTime(9, 0).ms() })), at = now() + 1)
        arrive(list(-1)); assertEquals(3, agenda.waiting())
        arrive(list(1)); assertEquals(2, agenda.waiting()) // its own answer was lost
    }

    @Test fun savingWhatIsAlreadySoSendsNothing() {
        arrive(agenda(item(1, "Một", "2027-03-02 09:00")))
        agenda.change(Form.of(agenda.event(1)!!))
        assertEquals(0, agenda.waiting())
    }

    @Test fun oddTexts() {
        val long = "Họp 🎉👩‍👩‍👧 ".repeat(3000).trim()
        val id = save(long, "2027-03-01 14:20", 0, "note" to "a\"b\\c\n\u0000d")
        killed()
        assertEquals(long, agenda.event(id)!!.title)
        store.agendaResend() // in many pieces
        assertTrue(relay.posts.size > 1 || sent().single().getString("title") == long)
        ring("2027-03-01 14:20")
        assertEquals(1, shown().size)
    }

    @Test fun whatIsWrongIsSaid() {
        fun j(vararg p: Pair<String, Any>) = J("kind" to "event", "title" to "a", "start" to "2027-03-02 10:00", "end" to "", "all_day" to false, "repeat" to "", "until" to "", *p)
        val now = wall("2027-03-01 14:00")!!
        fun wrong(vararg p: Pair<String, Any>) = Agenda.check(j(*p), now).first.isNotEmpty()
        fun warns(vararg p: Pair<String, Any>) = Agenda.check(j(*p), now).let { it.first.isEmpty() && it.second.isNotEmpty() }
        assertFalse(wrong()); assertFalse(warns())
        assertTrue(wrong("title" to " \n")); assertTrue(wrong("start" to "")); assertFalse(wrong("start" to "", "kind" to "todo"))
        assertTrue(wrong("end" to "2027-03-02 09:59")); assertFalse(wrong("start" to "2027-03-02 23:00", "end" to "2027-03-03 01:00"))
        assertTrue(wrong("repeat" to "daily", "until" to "2027-03-01")); assertFalse(wrong("until" to "2027-03-01"))
        assertTrue(warns("start" to "2027-03-01 13:59")); assertFalse(warns("start" to "2027-03-01 00:00", "all_day" to true)); assertTrue(warns("start" to "2027-02-28 00:00", "all_day" to true))
        assertFalse(warns("start" to "2027-02-01 09:00", "repeat" to "daily")); assertTrue(warns("start" to "2027-02-01 09:00", "repeat" to "daily", "until" to "2027-02-05"))
    }

    // ---- reminders ----

    @Test fun ringsByItselfOnTheMinute() {
        arrive(agenda(item(1, "Họp với anh Trọng", "2027-03-01 15:00", 60, "place" to "Phòng A", "people" to "anh Trọng"), item(2, "Mai", "2027-03-02 09:00")))
        assertEquals(at("2027-03-01 14:45"), alarm()!!.triggerAtMs)
        assertTrue(alarm()!!.isAllowWhileIdle || alarm()!!.alarmClockInfo != null)
        assertEquals(0, shown().size)
        killed() // swiped away: the alarm starts the app anew
        ring("2027-03-01 14:45")
        val n = shown().single()
        assertEquals("event:1:${at("2027-03-01 15:00")}", n.tag)
        assertEquals("agenda", n.notification.channelId)
        assertEquals(NotificationManager.IMPORTANCE_HIGH, notes.getNotificationChannel("agenda").importance)
        assertNotNull(notes.getNotificationChannel("agenda").sound)
        assertEquals("15:00–16:00, còn 15 phút\nỞ: Phòng A\nVới: anh Trọng", text(n.notification))
        // A locked phone shows no names.
        assertEquals(Notification.VISIBILITY_PRIVATE, n.notification.visibility)
        assertEquals("Đến giờ một lịch hẹn", n.notification.publicVersion.extras.getString(Notification.EXTRA_TEXT))
        assertEquals(listOf("Nhắc lại 10 phút"), n.notification.actions.map { it.title })
        assertEquals(n.tag, shadowOf(n.notification.contentIntent).savedIntent.getStringExtra("box"))
        assertEquals(at("2027-03-01 15:00"), alarm()!!.triggerAtMs)
        ring("2027-03-01 15:00")
        assertTrue(text(shown().single().notification).startsWith("Bắt đầu lúc 15:00"))
        assertEquals(at("2027-03-02 08:45"), alarm()!!.triggerAtMs)
    }

    @Test fun eachRingsOnce() {
        val list = arrayOf(item(1, "Họp", "2027-03-01 15:00"))
        arrive(agenda(*list))
        ring("2027-03-01 14:45")
        notes.cancelAll()
        killed()
        arrive(agenda(*list)); wake(Intent.ACTION_BOOT_COMPLETED)
        val due = J("type" to "due", "event" to 1, "time" to at("2027-03-01 15:00"), "before" to 15, "title" to "Họp", "text" to "x")
        arrive(due); arrive(due)
        assertEquals(0, shown().size)
        // The clock goes back, and the same minute comes again.
        Bells(app).run(at("2027-03-01 14:00")); Bells(app).run(at("2027-03-01 14:45"))
        assertEquals(0, shown().size)
        assertEquals(at("2027-03-01 15:00"), alarm()!!.triggerAtMs)
        // Moved: the new time rings, also when it was moved back to where it was.
        clock("2027-03-01 14:50")
        arrive(agenda(item(1, "Họp", "2027-03-01 16:00", 60, "set" to now())))
        ring("2027-03-01 15:00"); assertEquals(0, shown().size)
        ring("2027-03-01 15:45"); assertEquals(1, shown().size)
    }

    @Test fun movedAwayAndBackItRingsAgain() {
        arrive(agenda(item(1, "Họp", "2027-03-01 15:00", 60, "remind" to JSONArray(listOf(0)))))
        arrive(J("type" to "due", "event" to 1, "time" to at("2027-03-01 15:00"), "before" to 0, "title" to "Họp", "text" to "x")) // a computer whose clock is ahead
        assertEquals(1, shown().size); notes.cancelAll()
        arrive(agenda(item(1, "Họp", "2027-03-01 17:00", 60, "set" to now() - 1)))
        arrive(agenda(item(1, "Họp", "2027-03-01 15:00", 60, "remind" to JSONArray(listOf(0)), "set" to now())))
        ring("2027-03-01 15:00")
        assertEquals(1, shown().size)
    }

    @Test fun theComputersWordRingsWhenThePhoneDidNot() {
        fun due(id: Int, time: String, before: Int = 0) = arrive(J("type" to "due", "event" to id, "time" to at(time), "before" to before, "title" to "Lạ", "text" to "Lúc $time"))
        due(7, "2027-03-01 14:00")
        assertEquals("Lạ", shown().single().notification.extras.getString(Notification.EXTRA_TITLE))
        due(8, "2027-03-01 11:00") // too old
        assertEquals(1, shown().size)
        // Deleted or moved here, and the computer has not heard of it.
        arrive(agenda(item(1, "Một", "2027-03-01 14:10"), item(2, "Hai", "2027-03-01 14:10")))
        drop(1); save("Hai", "2027-03-01 18:00", 2)
        clock("2027-03-01 14:10")
        due(1, "2027-03-01 14:10"); due(2, "2027-03-01 14:10")
        assertEquals(1, shown().size)
    }

    @Test fun whatWasMissedRingsLateAndSaysSo() {
        arrive(agenda(item(1, "Vừa qua", "2027-03-01 15:00", 0), item(2, "Còn dở", "2027-03-01 14:30", 300), item(3, "Lâu rồi", "2027-03-01 14:10", 30), item(4, "Sắp tới", "2027-03-01 17:00", 60, "remind" to JSONArray(listOf(1440, 120)), "set" to at("2027-02-20 08:00"))))
        notes.cancelAll()
        ring("2027-03-01 16:30") // the phone was off
        assertEquals(setOf("1", "2", "4"), shown().map { it.tag.split(":")[1] }.toSet())
        assertEquals("Bắt đầu lúc 15:00\nNhắc trễ, đáng lẽ lúc 15:00", text(shown().first { it.tag.startsWith("event:1:") }.notification))
        assertTrue(text(shown().first { it.tag.startsWith("event:4:") }.notification).startsWith("17:00–18:00, còn 30 phút"))
        notes.cancelAll()
        wake(Intent.ACTION_BOOT_COMPLETED)
        assertEquals(0, shown().size)
    }

    @Test fun aReminderFromBeforeItWasMadeStaysQuiet() {
        save("Gấp", "2027-03-01 14:05")
        Bells(app).run()
        assertEquals(0, shown().size)
        store.agendaResend()
        val cid = sent().single().getString("id")
        arrive(agenda(item(3, "Gấp", "2027-03-01 14:05", 0, "made" to cid, "set" to now()), cid = cid))
        assertEquals(0, shown().size)
        ring("2027-03-01 14:05")
        assertEquals(1, shown().size)
        // A reminder added to one that is near does not ring at once either.
        save("Gần", "2027-03-01 14:30", 0, "remind" to JSONArray(listOf(0)))
        val id = agenda.items().first { it.title == "Gần" }.id
        save("Gần", "2027-03-01 14:30", id, "remind" to JSONArray(listOf(30, 0)))
        Bells(app).run()
        assertEquals(1, shown().size)
    }

    @Test fun madeOfflineItRingsOnceUnderBothNumbers() {
        val id = save("Họp", "2027-03-01 15:00")
        Bells(app).run()
        store.agendaResend()
        ring("2027-03-01 14:45")
        assertEquals("event:$id:${at("2027-03-01 15:00")}", shown().single().tag)
        val cid = sent().single().getString("id")
        arrive(agenda(item(3, "Họp", "2027-03-01 15:00", 0, "made" to cid, "set" to at("2027-03-01 14:00")), cid = cid))
        assertEquals("event:$id:${at("2027-03-01 15:00")}", shown().single().tag) // stays, and does not ring anew
        ring("2027-03-01 15:00")
        assertEquals("event:3:${at("2027-03-01 15:00")}", shown().single().tag) // one, not two
    }

    @Test fun twoAtTheSameMinute() {
        arrive(agenda(item(1, "Một", "2027-03-01 15:00"), item(2, "Hai", "2027-03-01 14:45", 60, "remind" to JSONArray(listOf(0))), item(3, "Ba", "2027-03-01 15:15", 60, "remind" to JSONArray(listOf(30, 30)))))
        ring("2027-03-01 14:45")
        assertEquals(3, shown().size)
        assertEquals(at("2027-03-01 15:00"), alarm()!!.triggerAtMs)
    }

    @Test fun aWholeDayRingsFromEight() {
        arrive(agenda(item(1, "Nghỉ", "2027-03-02 00:00", 0, "all_day" to true, "remind" to JSONArray(listOf(60, 0)))))
        assertEquals(at("2027-03-02 07:00"), alarm()!!.triggerAtMs)
        ring("2027-03-02 07:00"); assertEquals("Hôm nay, cả ngày", text(shown().single().notification))
        assertEquals(at("2027-03-02 08:00"), alarm()!!.triggerAtMs)
    }

    @Test fun midnightIsNoBorder() {
        arrive(agenda(item(1, "Trực đêm", "2027-03-01 23:30", 120, "remind" to JSONArray(listOf(0))), item(2, "Sớm", "2027-03-02 00:05", 10)))
        assertEquals(at("2027-03-01 23:30"), alarm()!!.triggerAtMs)
        ring("2027-03-01 23:50")
        assertEquals("Mai, 00:05–00:15", text(shown().first { it.tag.startsWith("event:2:") }.notification))
        assertTrue(text(shown().first { it.tag.startsWith("event:1:") }.notification).contains("23:30–01:30 hôm sau"))
    }

    @Test fun doneOrDeletedIsQuiet() {
        arrive(agenda(item(1, "Gửi báo cáo", "2027-03-01 15:00", 0, "kind" to "todo", "remind" to JSONArray(listOf(0))), item(2, "Bỏ", "2027-03-01 15:00")))
        ring("2027-03-01 14:45"); assertEquals(1, shown().size)
        drop(2); agenda.change(tick(agenda.event(1)!!, at("2027-03-01 15:00"), true))
        Bells(app).run()
        assertTrue("nothing left", alarm()!!.triggerAtMs > now() + Event.DAY)
        ring("2027-03-01 15:00")
        arrive(agenda(at = now()))
        assertEquals(0, shown().size) // the old one is taken away too
    }

    @Test fun doneFromTheShade() {
        arrive(agenda(item(1, "Gửi báo cáo", "2027-03-01 15:00", 0, "kind" to "todo", "remind" to JSONArray(listOf(0)))))
        ring("2027-03-01 15:00")
        val n = shown().single()
        assertEquals(listOf("Xong", "Nhắc lại 10 phút"), n.notification.actions.map { it.title })
        if (android.os.Build.VERSION.SDK_INT >= 31) assertEquals(listOf(true, false), n.notification.actions.map { it.isAuthenticationRequired })
        else {
            shadowOf(app.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(true)
            press(n.tag, BellReceiver.DONE)
            assertFalse(agenda.event(1)!!.isDone(at("2027-03-01 15:00")))
            assertTrue(text(shown().single().notification).startsWith("🔒"))
            shadowOf(app.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
        }
        store.online = true
        press(n.tag, BellReceiver.DONE)
        assertTrue(agenda.event(1)!!.isDone(at("2027-03-01 15:00")))
        assertEquals(0, shown().size)
        Outbox.fail()
        assertEquals(listOf<Any>("event_done", 1, "2027-03-01", true), sent().single().let { listOf(it.getString("type"), it.getInt("event"), it.getString("day"), it.getBoolean("on")) })
    }

    @Test fun againInTenMinutes() {
        arrive(agenda(item(1, "Họp", "2027-03-01 15:00", 60)))
        ring("2027-03-01 15:00")
        val tag = shown().single().tag
        press(tag, BellReceiver.LATER)
        assertEquals(0, shown().size)
        killed(); wake(Intent.ACTION_BOOT_COMPLETED)
        assertEquals(at("2027-03-01 15:10"), alarm()!!.triggerAtMs)
        // The clock set back an hour must not make it seventy.
        Bells(app).run(at("2027-03-01 14:00")); assertEquals(at("2027-03-01 14:10"), alarm()!!.triggerAtMs)
        ring("2027-03-01 15:10")
        assertEquals(tag, shown().single().tag)
        assertFalse("Nhắc trễ" in text(shown().single().notification))
        press(tag, BellReceiver.LATER)
        drop(1)
        ring("2027-03-01 15:20")
        assertEquals(0, shown().size)
    }

    @Test fun clockAndZoneChanges() {
        arrive(agenda(item(1, "Họp", "2027-03-01 18:00"), item(2, "Nghỉ", "2027-03-02 00:00", 0, "all_day" to true, "remind" to JSONArray(listOf(0)))))
        // Tokyo is two hours ahead: the appointment is the same moment, a whole day the same date.
        TimeZone.setDefault(TimeZone.getTimeZone("Asia/Tokyo")); wake(Intent.ACTION_TIMEZONE_CHANGED)
        val (e, d) = agenda.event(1)!! to agenda.event(2)!!
        assertEquals("20:00–21:00", hours(e, e.starts(0, Long.MAX_VALUE / 2).single()))
        assertEquals(LocalDate.of(2027, 3, 2), d.shown(d.starts(0, Long.MAX_VALUE / 2).single()))
        assertEquals(LocalDateTime.of(2027, 3, 2, 8, 0).ms(), d.fires(d.starts(0, Long.MAX_VALUE / 2).single(), 0))
        TimeZone.setDefault(TimeZone.getTimeZone("America/Los_Angeles")); wake(Intent.ACTION_TIMEZONE_CHANGED)
        assertEquals(LocalDate.of(2027, 3, 2), d.shown(d.starts(0, Long.MAX_VALUE / 2).single()))
        val t = e.starts(0, Long.MAX_VALUE / 2).single()
        assertEquals("2027-03-01", e.key(t)) // the day the computer means
        TimeZone.setDefault(TimeZone.getTimeZone("Asia/Ho_Chi_Minh")); wake(Intent.ACTION_TIMEZONE_CHANGED)
        assertEquals(at("2027-03-01 17:45"), alarm()!!.triggerAtMs)
        // Set forward past it: rings late. Everything else is still ahead.
        ring("2027-03-01 18:20"); wake(Intent.ACTION_TIME_CHANGED)
        assertEquals(1, shown().size)
        assertEquals(at("2027-03-02 08:00"), alarm()!!.triggerAtMs)
    }

    @Test @Config(sdk = [31, 35]) fun withoutPermissionItStillRings() {
        ShadowAlarmManager.setCanScheduleExactAlarms(false)
        arrive(agenda(item(1, "Họp", "2027-03-01 15:00")))
        assertEquals(at("2027-03-01 14:45"), alarm()!!.triggerAtMs)
        ShadowAlarmManager.setCanScheduleExactAlarms(true)
        wake(AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED)
        assertEquals(0L, alarm()!!.windowLengthMs)
    }

    @Test fun theSystemKnowsWhomToCall() {
        for (a in listOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED, Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED, "android.app.action.SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED"))
            assertTrue(a, app.packageManager.queryBroadcastReceivers(Intent(a).setPackage(app.packageName), 0).any { it.activityInfo.name.endsWith(".BellReceiver") })
        val asked = app.packageManager.getPackageInfo(app.packageName, android.content.pm.PackageManager.GET_PERMISSIONS).requestedPermissions!!.toList()
        assertTrue("android.permission.USE_EXACT_ALARM" in asked)
    }

    @Test fun farAwayAndMany() {
        // Beyond the two months that the computer lists.
        arrive(agenda(item(1, "Cưới Lan", "2027-09-12 10:00", 0, "times" to JSONArray())))
        assertEquals(at("2027-09-12 10:00"), agenda.event(1)!!.starts(0, Long.MAX_VALUE / 2).single())
        assertEquals(now() + 30 * Event.DAY, alarm()!!.triggerAtMs) // looks again
        val all = (1..300).map { i -> item(i, "Lịch $i", "2027-03-02 09:00", 30, "repeat" to "daily", "times" to JSONArray((1L..60).map { today.plusDays(it).atTime(9, 0).ms() })) }
        arrive(agenda(*all.toTypedArray(), at = now() + 1))
        val began = System.nanoTime()
        repeat(5) { Bells(app).run() }
        assertTrue("${(System.nanoTime() - began) / 5_000_000} ms", System.nanoTime() - began < 5_000_000_000)
        assertEquals(at("2027-03-02 08:45"), alarm()!!.triggerAtMs)
    }

    // ---- the store ----

    @Test fun version7KeepsEverything() {
        store.apply(J("type" to "status", "text" to "bận"))
        store.put("assistant", "note", "giữ lại")
        store.writableDatabase.run { listOf("agenda", "agenda_out", "rung", "bells").forEach { execSQL("DROP TABLE $it") }; version = 7 }
        app.getSharedPreferences("link", 0).edit().putBoolean("synced", true).commit()
        killed()
        assertTrue(store.needsSync()) // the calendar has to come
        assertEquals("giữ lại", store.messages("assistant").single().text)
        assertEquals(listOf<String>(), titles())
        arrive(agenda(item(1, "Một", "2027-03-02 09:00")))
        save("Hai", "2027-03-02 09:00")
        killed()
        assertEquals(listOf("Một", "Hai"), titles())
        assertEquals(9, store.readableDatabase.version)
    }
}
