package vn.deskdive.phone

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.os.SystemClock
import android.view.View
import android.widget.CheckBox
import android.widget.EditText
import android.widget.TextView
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
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration
import java.time.LocalDate
import java.util.TimeZone

/** The calendar as the owner uses it. It is Monday 1 March 2027, 14:05. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w411dp-h891dp-420dpi", instrumentedPackages = ["vn.deskdive.phone"])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AgendaScreenTest {
    private val relay = FakeRelay()
    private val key = Key(ByteArray(32) { 7 })
    private val zone = TimeZone.getDefault()
    private val today = LocalDate.of(2027, 3, 1)

    @Before fun start() {
        TimeZone.setDefault(TimeZone.getTimeZone("Asia/Ho_Chi_Minh"))
        ShadowDialog.reset(); fresh()
        ShadowSystemClock.advanceBy(Duration.ofMillis(at("2027-03-01 14:05") - now()))
    }
    @After fun end() { relay.close(); TimeZone.setDefault(zone); fresh() }

    private fun now() = SystemClock.uptimeMillis()
    private fun at(s: String) = wall(s)!!.ms()
    private fun net(on: Boolean) = RuntimeEnvironment.getApplication().getSharedPreferences("link", 0).edit().putString("relay", if (on) relay.url else "http://127.0.0.1:1").commit()
    private fun sent(type: String) = relay.posts.map { JSONObject(key.open(Key.TO_PC, it)!!) }.filter { it.getString("type") == type }

    private fun item(id: Int, title: String, start: String, end: String = "", vararg p: Pair<String, Any>) = J("event" to id, "rev" to 2, "kind" to "event", "title" to title, "place" to "", "people" to "", "note" to "",
        "start" to start, "end" to end, "all_day" to false, "remind" to JSONArray(listOf(15, 0)), "repeat" to "", "until" to "", "length" to if (end.isEmpty()) 0 else (at(end) - at(start)) / 60_000,
        "done" to JSONArray(), "times" to JSONArray(if (start.isEmpty()) listOf<Long>() else listOf(at(start))), "made" to "", "set" to 0, *p)
    private val week = arrayOf(
        item(1, "Họp sáng cả đội", "2027-02-01 09:00", "2027-02-01 09:15", "repeat" to "weekdays", "place" to "https://meet.google.com/abc-defg-hij", "times" to JSONArray((-7L..60).map { today.plusDays(it) }.filter { it.dayOfWeek.value < 6 }.map { it.atTime(9, 0).ms() })),
        item(2, "Họp với anh Trọng về bản 2.14", "2027-03-01 14:00", "2027-03-01 15:00", "place" to "Phòng họp lầu 3", "people" to "anh Trọng, chị Hà"),
        item(3, "Gọi khách ở Bình Dương", "2027-03-01 14:30", "2027-03-01 15:30", "note" to "Hỏi số liệu tháng 2, xem admin.kho.vn/orders/48213 trước"),
        item(4, "Gửi báo cáo tuần", "2027-03-01 17:00", "", "kind" to "todo", "remind" to JSONArray(listOf(0))),
        item(5, "Trả lời mail của kế toán", "2027-03-01 11:00", "", "kind" to "todo", "done" to JSONArray(listOf("2027-03-01"))),
        item(6, "Gia hạn tên miền", "2027-02-26 10:00", "", "kind" to "todo"),
        item(7, "Mua quà sinh nhật cho mẹ", "", "", "kind" to "todo", "remind" to JSONArray()),
        item(8, "Dọn ổ cứng", "", "", "kind" to "todo", "done" to JSONArray(listOf(""))),
        item(9, "Đi Đà Nẵng", "2027-03-05 00:00", "2027-03-07 00:00", "all_day" to true, "length" to 3 * 1440, "people" to "cả nhà"),
        item(10, "Bảo trì máy chủ kho Củ Chi, chuyển dữ liệu sang ổ mới và kiểm tra lại toàn bộ bản sao lưu", "2027-03-02 23:00", "2027-03-03 01:30"),
        item(11, "Sinh nhật Lan 🎂", "2020-04-20 00:00", "", "all_day" to true, "repeat" to "yearly", "times" to JSONArray(listOf(at("2027-04-20 00:00")))),
    )
    private fun agenda(vararg i: JSONObject, cid: String = "") = J("type" to "agenda", "at" to now(), "items" to JSONArray(i.toList()), "cid" to cid)
    private fun open(vararg i: JSONObject = week) = Screen().also { s ->
        Day.fill(s.store); net(true); s.store.apply(agenda(*i)); s.settle(); s.tap("Lịch")
    }
    private fun top() = ShadowDialog.getShownDialogs().last { it.isShowing }
    private fun dialog() = top().window!!.decorView
    private fun field(hint: String) = all(dialog()).filterIsInstance<EditText>().first { hint in "${it.hint}" }
    private fun shade() = Notifier(RuntimeEnvironment.getApplication()).flush()

    /** Anything that can be tapped is at least 48dp in both directions and has words for a screen reader. */
    private fun check(s: Screen, of: View = s.a.window.decorView) {
        s.settle()
        val min = s.a.dp(48) - 1
        all(of).filter { it.hasOnClickListeners() && it.isShown && it.width > 0 }.forEach { v ->
            val says = all(v).joinToString(" ") { (it as? TextView)?.text?.toString().orEmpty() + (it.contentDescription ?: "") }.trim()
            assertTrue("$says is ${v.width}x${v.height}, needs $min", v.height >= min && v.width >= min)
            assertTrue("$v says nothing", says.isNotEmpty())
        }
    }

    private fun shots(name: String, qualifiers: String, scale: Float = 1f) {
        RuntimeEnvironment.setQualifiers(qualifiers); RuntimeEnvironment.setFontScale(scale)
        val s = open()
        s.shot("$name-40-lich"); check(s)
        s.list.scrollToPosition(s.list.adapter!!.itemCount - 1); s.shot("$name-40-lich-cuoi"); check(s)
        s.list.scrollToPosition(0)
        s.a.look(null, java.time.YearMonth.of(2027, 3)); s.shot("$name-41-thang"); check(s)
        s.a.look(LocalDate.of(2027, 3, 5), java.time.YearMonth.of(2027, 3)); s.shot("$name-42-ngay"); check(s)
        s.a.look(null, null)
        s.a.open("event:3:${at("2027-03-01 14:30")}"); s.shot("$name-43-hen"); check(s)
        s.a.open("event:4:${at("2027-03-01 17:00")}"); s.shot("$name-44-viec"); check(s)
        s.tap("Sửa"); s.shot("$name-45-sua", dialog()); check(s, dialog()); s.tap("Thôi, không lưu")
        s.a.open("event:1:${at("2027-03-02 09:00")}"); s.tap("Sửa"); s.shot("$name-46-sua-lap", dialog()); check(s, dialog()); s.tap("Thôi, không lưu")
        s.tap("Xoá"); s.shot("$name-47-xoa", dialog()); s.tap("Thôi")
        s.a.open(null); s.tap("Thêm"); s.shot("$name-48-them", dialog()); check(s, dialog()); s.tap("Lưu"); s.shot("$name-48-them-loi", dialog()); s.tap("Thôi, không lưu")
        s.store.apply(agenda()); s.store.online = false; s.shot("$name-49-trong")
        s.tap("Thêm"); field("Tên").setText("Họp với chị Hà"); s.tap("Lưu"); s.shot("$name-49-chua-gui"); check(s)
    }
    @Test fun dark() = shots("toi", "w411dp-h891dp-night-420dpi")
    @Test fun light() = shots("sang", "w411dp-h891dp-notnight-420dpi")
    @Test fun bigText() = shots("chu-to", "w360dp-h640dp-notnight-xhdpi", 1.3f)

    @Test @Config(qualifiers = "w411dp-h3000dp-420dpi") fun theListSaysWhatMatters() {
        val s = open()
        s.has("Hôm nay, thứ Hai 01/03", "Chưa làm, đã qua ngày · 1", "Gia hạn tên miền", "đang diễn ra · trùng giờ", "Chưa hẹn giờ · 1", "Mai", "Thứ Sáu 05/03", "tới hết 07/03", "Thứ Ba 20/04", "Lịch · 4")
        val t = s.texts()
        fun i(w: String) = t.indexOfFirst { it == w }
        assertTrue(i("Hôm nay") < i("Chưa làm, đã qua ngày · 1") && i("Chưa làm, đã qua ngày · 1") < i("Chưa hẹn giờ · 1") && i("Chưa hẹn giờ · 1") < i("Mai"))
        assertEquals(2, t.count { it.startsWith("trùng giờ") || "· trùng giờ" in it })
        s.type("thứ 6 nhắc tôi gửi mail"); s.tap("Gửi")
        assertEquals("assistant", MainActivity.showing) // the words go to the assistant
    }

    @Test fun emptySaysHow() { open().run { store.apply(agenda()); has("Chưa có lịch nào", "mai 3h chiều họp với khách"); tap("mai 3h chiều họp với khách"); assertEquals("mai 3h chiều họp với khách", "${input.text}") } }

    @Test fun anotherDay() {
        val s = open()
        s.tap("Ngày sau"); s.has("Mai, thứ Ba 02/03", "Bảo trì"); s.lacks("Gửi báo cáo tuần")
        s.tap("Ngày sau"); s.has("Thứ Tư 03/03", "02/03", "23:00 →") // still goes on after midnight
        s.tap("Thứ Tư 03/03. Mở lịch tháng"); s.has("Tháng 3/2027")
        s.tap("Tháng sau"); s.has("Tháng 4/2027"); s.tap("Thứ Ba 20/04, 2 lịch"); s.has("Sinh nhật Lan 🎂", "Họp sáng cả đội")
        s.tap("Về hôm nay"); s.has("Hôm nay, thứ Hai 01/03", "Gửi báo cáo tuần")
        s.tap("Ngày trước"); s.has("Hôm qua, chủ Nhật 28/02", "Không có lịch")
        s.a.onBackPressed(); s.has("Gửi báo cáo tuần")
        s.a.onBackPressed(); s.has("Cần bạn quyết · 2")
    }

    @Test fun addedOfflineItShowsRingsAndLeavesLater() {
        val s = open(); s.store.online = false
        s.tap("Thêm")
        s.tap("Lưu"); s.has("Bạn chưa ghi tên."); assertTrue(top().isShowing)
        field("Tên").setText("  Họp   với chị Hà "); field("Ở đâu").setText("meet.google.com/x")
        s.tap("Giờ kết thúc 16:00"); (top() as TimePickerDialog).run { updateTime(14, 30); getButton(-1).performClick() }
        s.has("Giờ kết thúc đang trước giờ bắt đầu.")
        s.tap("Giờ bắt đầu 15:00"); (top() as TimePickerDialog).run { updateTime(16, 0); getButton(-1).performClick() }
        s.tap("Giờ kết thúc 15:30"); (top() as TimePickerDialog).run { updateTime(16, 45); getButton(-1).performClick() }
        s.tap("30 phút"); s.tap("Đúng giờ")
        s.tap("Lưu")
        assertTrue(ShadowDialog.getShownDialogs().none { it.isShowing })
        s.has("Họp với chị Hà", "chưa gửi", "1 thay đổi chưa gửi tới máy tính")
        assertEquals(0, relay.posts.size)
        s.store.online = true; s.store.agendaResend()
        val m = sent("event_save").single()
        assertEquals(listOf<Any>("Họp với chị Hà", "2027-03-01 16:00", "2027-03-01 16:45", "[30,15]", "meet.google.com/x", 0), listOf(m.getString("title"), m.getString("start"), m.getString("end"), "${m.get("remind")}", m.getString("place"), m.getInt("event")))
        s.has("chờ máy tính")
        s.store.apply(agenda(*week, item(20, "Họp với chị Hà", "2027-03-01 16:00", "2027-03-01 16:45", "made" to m.getString("id")), cid = m.getString("id")))
        s.lacks("chờ máy tính"); s.lacks("thay đổi")
    }

    @Test fun editedAndDeleted() {
        val s = open()
        s.a.open("event:3:${at("2027-03-01 14:30")}")
        s.has("Trùng giờ với", "Họp với anh Trọng về bản 2.14 (14:00–15:00)", "Đúng giờ".lowercase())
        s.tap("Sửa")
        s.tap("Ngày bắt đầu Thứ Hai 01/03"); (top() as DatePickerDialog).run { updateDate(2027, 2, 4); getButton(-1).performClick() }
        s.has("Thứ Năm 04/03"); s.tap("Lưu")
        s.has("Thứ Năm 04/03", "14:30–15:30"); s.lacks("Trùng giờ") // the page went along
        Outbox.fail()
        assertEquals(listOf<Any>(3, 2, "2027-03-04 14:30", "2027-03-04 15:30"), sent("event_save").single().let { listOf(it.getInt("event"), it.getInt("rev"), it.getString("start"), it.getString("end")) })
        s.tap("Xoá"); s.has("Xoá \"Gọi khách ở Bình Dương\"?"); s.tap("Thôi"); s.has("Ghi chú")
        s.tap("Xoá"); all(dialog()).filterIsInstance<TextView>().last { "${it.text}" == "Xoá" }.let { v -> generateSequence<View>(v) { it.parent as? View }.first { it.hasOnClickListeners() }.performClick() }
        s.lacks("Gọi khách ở Bình Dương")
        s.a.open("event:1:${at("2027-03-02 09:00")}")
        s.tap("Xoá"); s.has("Xoá mọi lần"); s.tap("Chỉ xoá thứ Ba 02/03")
        s.store.agenda.event(1)!!.let { e -> assertEquals(listOf(3, 4), e.starts(at("2027-03-02 00:00"), at("2027-03-05 00:00")).map { t -> local(t).dayOfMonth }) }
        Outbox.fail()
        assertEquals("2027-03-02", sent("event_drop").single { it.getInt("event") == 1 }.getString("day"))
        s.a.open("event:3:${at("2027-03-01 14:30")}"); s.has("Không còn ở đây")
    }

    @Test fun tickedInTheList() {
        val s = open()
        s.tap("Đánh dấu xong: Gửi báo cáo tuần"); s.has("Lịch · 3")
        assertTrue(all(s.list).filterIsInstance<CheckBox>().first { "Gửi báo cáo" in "${it.contentDescription}" }.isChecked)
        s.tap("Đánh dấu xong: Mua quà sinh nhật cho mẹ")
        Outbox.fail()
        assertEquals(listOf("2027-03-01", ""), sent("event_done").map { it.getString("day") })
    }

    @Test fun aTodoNeedsNoTime() {
        val s = open()
        s.tap("Thêm"); s.tap("Việc cần làm"); field("Tên").setText("Mua sữa"); s.tap("Bỏ ngày giờ"); s.tap("Lưu"); Outbox.fail()
        assertEquals(listOf("todo", "", "", "[]"), sent("event_save").single().let { listOf(it.getString("kind"), it.getString("start"), it.getString("end"), "${it.get("remind")}") })
        s.tap("Thêm"); s.tap("Việc cần làm"); field("Tên").setText("Nộp thuế"); s.tap("Cả ngày"); s.tap("Hằng tháng"); s.has("Lặp tới hết"); s.tap("Lưu"); Outbox.fail()
        assertEquals(listOf("2027-03-01 00:00", "[0]", "monthly", "true"), sent("event_save")[1].let { listOf(it.getString("start"), "${it.get("remind")}", it.getString("repeat"), "${it.get("all_day")}") })
        s.tap("Thêm"); s.tap("Cả ngày"); s.tap("Cả ngày"); s.has("15:00", "16:00") // and back as it was
    }

    @Test fun theFormOutlivesATurnedPhoneAndAStrayBack() {
        val s = open()
        s.tap("Thêm"); field("Tên").setText("Họp dài")
        s.run.recreate(); s.settle()
        assertEquals("Họp dài", "${field("Tên").text}")
        top().cancel(); s.settle()
        s.has("Bỏ những gì vừa nhập?"); s.tap("Nhập tiếp")
        assertEquals("Họp dài", "${field("Tên").text}")
        top().cancel(); s.settle(); s.tap("Bỏ, không lưu")
        s.tap("Thêm"); assertEquals("", "${field("Tên").text}")
        top().cancel(); s.settle(); s.lacks("Bỏ những gì") // nothing typed, nothing asked
    }

    @Test fun aReminderOpensItsItem() {
        val s = open()
        s.a.open(null); s.tap("Việc")
        shadowOf(s.a.loader.looper).idle()
        s.run.newIntent(android.content.Intent().putExtra("box", "event:2:${at("2027-03-01 14:00")}")); s.settle()
        s.has("Phòng họp lầu 3", "Đang diễn ra"); s.lacks("Giao việc cho trợ lý")
        s.a.onBackPressed(); s.has("Chưa làm, đã qua ngày · 1")
    }

    @Test fun aCalendarButtonOnACard() {
        val s = open()
        val b = JSONArray(listOf(JSONArray(listOf("calendar", "Thêm vào lịch")), JSONArray(listOf("close", "Kết thúc việc"))))
        s.store.apply(J("type" to "card", "task" to 30, "rev" to 1, "heading" to "📅 Có hẹn", "from" to "Đỗ Minh", "title" to "Hẹn họp 15:00 mai", "body" to "TÓM TẮT\nMinh hẹn họp 15:00 mai.", "copy" to "", "chat" to "", "status" to "waiting", "kind" to "reply", "mine" to false, "channel" to "", "thread" to "", "buttons" to b))
        s.a.open("task:30"); s.shot("sang-40-nut-lich"); check(s)
        s.tap("Thêm vào lịch"); s.has(Pages.LEAVING); s.lacks("Thêm vào lịch\n")
        assertEquals("calendar", s.store.tap(s.store.task(30)!!)!!.action)
        Outbox.fail(); s.has("Đã gửi lựa chọn")
        assertEquals("calendar", sent("action").single().getString("action"))
        s.a.open(null); s.store.apply(JSONObject(s.store.task(30)!!.json.toString()).put("rev", 2)); s.store.remind(); shade()
        val n = RuntimeEnvironment.getApplication().getSystemService(android.app.NotificationManager::class.java).activeNotifications.first { it.tag == "task:30" }.notification
        assertEquals(listOf("Thêm vào lịch", "Kết thúc việc", "Nhắn thêm"), n.actions.map { "${it.title}" })
    }

    @Test fun pingTellsTheVersion() {
        open().run.pause().stop().start().resume(); Outbox.fail()
        assertEquals(Updater.version(org.robolectric.RuntimeEnvironment.getApplication()), sent("ping").single().getString("app"))
    }

    @Test fun threeHundredScrollFast() {
        val s = open(*(1..300).map { i -> item(i, "Lịch số $i " + "rất dài ".repeat(i % 40), today.plusDays(i / 6L).atTime(8 + i % 6, 0).let(::wall), "", "times" to JSONArray(listOf(today.plusDays(i / 6L).atTime(8 + i % 6, 0).ms()))) }.toTypedArray())
        assertTrue(s.list.adapter!!.itemCount > 300)
        val began = System.nanoTime()
        repeat(200) { s.list.scrollBy(0, 800); s.list.measure(View.MeasureSpec.makeMeasureSpec(s.list.width, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(s.list.height, View.MeasureSpec.EXACTLY)) }
        assertTrue(s.list.childCount in 3..30)
        assertTrue("${(System.nanoTime() - began) / 1_000_000} ms", System.nanoTime() - began < 10_000_000_000)
        val pages = System.nanoTime()
        repeat(5) { s.a.load(); s.settle() }
        assertTrue("${(System.nanoTime() - pages) / 5_000_000} ms", System.nanoTime() - pages < 5_000_000_000)
    }
}
