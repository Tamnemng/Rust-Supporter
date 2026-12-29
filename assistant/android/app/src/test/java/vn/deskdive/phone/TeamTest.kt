package vn.deskdive.phone

import android.view.View
import android.widget.EditText
import android.widget.Switch
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog

private fun helper(id: Int, name: String, job: String, on: Boolean = true, builtin: Boolean = true, open: Int = 0, done: Int = 0) =
    J("id" to id, "name" to name, "job" to job, "on" to on, "builtin" to builtin, "open" to open, "done" to done)
private fun team(vararg more: JSONObject) = J("type" to "helpers", "items" to JSONArray(listOf(
    helper(1, "Trực tin nhắn", "Đọc tin tới, tóm tắt và soạn sẵn câu trả lời", open = 2, done = 41),
    helper(2, "Lập trình", "Tìm lỗi, sửa code trên nhánh riêng", on = false), *more)))
private val OWN = helper(3, "Nghiên cứu", "Tìm hiểu, so sánh, tóm tắt có nguồn", builtin = false, open = 1)
private fun fact(id: Int, text: String, how: String, used: Int = 0) = J("id" to id, "text" to text, "how" to how, "at" to System.currentTimeMillis() - 86_400_000L * id, "used" to used)
private fun spent(runs: Int, all: Long, cached: Long) = J("runs" to runs, "in" to all, "cached" to cached, "out" to 9000)
private val USE = J("today" to spent(12, 640_000, 410_000), "week" to spent(96, 5_230_000, 3_900_000), "kinds" to JSONArray(listOf(
    J("name" to "Đọc tin", "runs" to 70, "avg" to 18_000), J("name" to "Làm việc", "runs" to 26, "avg" to 126_000))))
private val FACTS = listOf(fact(1, "Trả lời khách thì xưng em, gọi anh chị", "told", 14), fact(2, "Báo cáo viết ngắn, số liệu để lên đầu, không quá một trang", "told"), fact(3, "Bạn hay bỏ câu chào dài ở đầu tin", "guess", 2))
private fun memory(items: List<JSONObject> = FACTS, learning: Boolean = true, use: JSONObject? = USE) =
    J("type" to "memory", "learning" to learning, "items" to JSONArray(items)).apply { if (use != null) put("use", use) }

/** The team and the memory, on the real screens. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 35], qualifiers = "w411dp-h2000dp")
class TeamTest {
    @Before fun start() { ShadowDialog.reset(); fresh() }

    private fun open(box: String, vararg said: JSONObject) = Screen().apply {
        store.pair(CODE); store.needsSync(); store.online = true
        store.apply(J("type" to "pong", "version" to "0.5.0", "running" to 0, "left" to 99))
        said.forEach { store.apply(it) }
        a.open(box); settle()
        Outbox.clear()
    }
    private fun fields() = all(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<EditText>()
    private fun FakeRelay.use(s: Screen) = s.a.getSharedPreferences("link", 0).edit().putString("relay", url).commit()
    private fun wire(s: Screen, group: String) = s.store.team.wants(group).single().json

    @Test fun wayInFromTheFirstTab() {
        val s = open("team", team(OWN), memory())
        s.a.open(null)
        s.has("Đội trợ lý", "2 đang bật · 3 việc đang mở", "Trí nhớ", "2 điều bạn dặn", "1 chờ bạn xem")
        s.tap("Đội trợ lý"); s.has("Nghiên cứu", "Đang bật · 1 việc đang mở", "Đang tắt · chưa có việc nào", "2/3 đang bật")
        s.a.open(null); s.type("/trí"); s.tap("/trí nhớ"); s.has("Bạn đã dặn · 2")
    }

    @Test fun newOneWaitsThenSettles() {
        val s = open("team", team())
        s.tap("Thêm")
        fields()[0].setText("Viết lách"); fields()[1].setText("Viết email và bài đăng")
        s.tap("Lưu")
        s.has("Viết lách", "Đang gửi tới máy tính…")
        FakeRelay().use { it.use(s); Outbox.fail() }
        s.has("Chờ máy tính xác nhận…")
        s.store.apply(team()) // a list from before the change
        s.has("Chờ máy tính xác nhận…")
        s.store.apply(team(helper(4, "Viết lách", "Viết email và bài đăng", builtin = false)))
        s.lacks("Chờ máy tính"); s.has("Viết lách")
        assertEquals(1, s.texts().count { it == "Viết lách" })
    }

    @Test fun noConnectionKeepsTheWords() {
        val s = open("team", team())
        s.tap("Thêm"); fields()[0].setText("Viết lách"); fields()[1].setText("Viết email"); s.tap("Lưu")
        Outbox.fail()
        s.has("Chưa gửi được: không có mạng", "Viết email", "Gửi lại", "Bỏ thay đổi")
        s.tap("Sửa"); assertEquals("Viết email", "${fields()[1].text}")
        fields()[1].setText("Viết email dài"); s.tap("Lưu")
        assertEquals("Viết email dài", wire(s, "helpers").getString("job"))
        Outbox.fail(); s.tap("Bỏ thay đổi"); s.lacks("Viết lách")
    }

    @Test fun refusalIsSaid() {
        val s = open("team", team(OWN))
        s.tap("Nghiên cứu"); fields()[0].setText("Lập trình"); s.tap("Lưu")
        FakeRelay().use { it.use(s); Outbox.fail() }
        // Something else said meanwhile is not about this change.
        s.store.apply(J("type" to "text", "text" to "📉 Sắp hết số tin miễn phí")); s.lacks("Máy tính trả lời")
        s.store.apply(J("type" to "text", "text" to "⚠️ Đã có trợ lý tên Lập trình", "re" to wire(s, "helpers").getString("mid")))
        s.has("Máy tính trả lời: Đã có trợ lý tên Lập trình", "Gửi lại")
        s.store.apply(team(OWN)); s.has("Máy tính trả lời")
        s.tap("Bỏ thay đổi"); s.has("Nghiên cứu"); s.lacks("Máy tính trả lời")
    }

    @Test fun theNumberGoesAsN() {
        val s = open("team", team(OWN))
        val w = s.store.team.add(J("type" to "helper_drop", "id" to 3))
        FakeRelay().use { r -> r.use(s); assertNull(s.store.team.send(w)) }
        assertTrue(wire(s, "helpers").getString("mid").length > 20)
        s.store.apply(team()); assertTrue(s.store.team.wants("helpers").isEmpty())
    }

    @Test fun onlyOwnOnesCanBeDropped() {
        val s = open("team", team(OWN))
        s.tap("Lập trình"); s.lacks("Xoá trợ lý này"); s.tap("Thôi")
        s.tap("Nghiên cứu"); s.tap("Xoá trợ lý này"); s.has("Xoá \"Nghiên cứu\"?")
        assertTrue(s.store.team.wants("helpers").isEmpty())
        s.tap("Xoá"); s.has("Đang xoá, đang gửi")
        assertEquals("helper_drop", wire(s, "helpers").getString("type"))
    }

    @Test fun switchSendsTheWholeHelper() {
        val s = open("team", team())
        val sw = all(s.a.window.decorView).filterIsInstance<Switch>().first { it.contentDescription == "Lập trình" }
        sw.performClick(); s.settle()
        wire(s, "helpers").let { assertTrue(it.getBoolean("on")); assertEquals("Tìm lỗi, sửa code trên nhánh riêng", it.getString("job")); assertEquals(2, it.getInt("id")) }
        s.has("Đang bật · chưa có việc nào")
        Outbox.fail(); s.has("Chưa gửi được", "Đang tắt · chưa có việc nào")
    }

    @Test fun typedWordsOutliveTheForm() {
        val s = open("memory", memory())
        s.tap("Thêm"); fields()[0].setText("Thứ 6 không họp"); s.tap("Thôi")
        s.tap("Thêm"); assertEquals("Thứ 6 không họp", "${fields()[0].text}"); s.has("gõ dở")
        s.tap("Bỏ phần gõ dở"); assertEquals("", "${fields()[0].text}")
    }

    @Test fun guessIsKeptOrDropped() {
        val s = open("memory", memory())
        s.has("Tự rút ra, chờ bạn xem · 1", "Bạn hay bỏ câu chào dài ở đầu tin")
        s.tap("Đúng rồi")
        assertEquals("memory_keep", wire(s, "memory").getString("type")); assertEquals(3, wire(s, "memory").getInt("id"))
        s.store.apply(memory(FACTS.take(2) + fact(3, "Bạn hay bỏ câu chào dài ở đầu tin", "told")))
        s.lacks("Tự rút ra, chờ"); s.has("Bạn đã dặn · 3")
        assertTrue(s.store.team.wants("memory").isEmpty())
    }

    @Test fun learningSwitch() {
        val s = open("memory", memory())
        s.tap("Tự học từ cách bạn làm")
        assertFalse(wire(s, "memory").getBoolean("on")); s.has("Đang gửi")
        s.store.apply(memory(learning = false)); assertTrue(s.store.team.wants("memory").isEmpty())
    }

    @Test fun contextUseInWordsAndNeverInvented() {
        val s = open("memory", memory())
        s.has("Context đã dùng", "640 nghìn token", "12 lần chạy · 64% là đọc lại", "5,2 triệu token", "Làm việc", "126 nghìn token")
        s.store.apply(memory(use = null)); s.has("Máy tính chưa gửi số nào."); s.lacks("nghìn token")
        s.store.apply(memory(use = J("today" to spent(0, 0, 0), "week" to spent(0, 0, 0), "kinds" to JSONArray()))); s.has("chưa ghi lần chạy nào"); s.lacks("%")
    }

    @Test fun oldComputerIsNamed() {
        val s = open("team", J("type" to "pong", "version" to "0.4.2", "running" to 0, "left" to 99))
        s.has("Máy tính cần bản mới", "bản 0.4.2", "Tải lại từ máy tính"); s.lacks("Thêm")
        s.a.open("memory"); s.has("Máy tính cần bản mới")
        s.a.open(null); s.has("Cần bản mới trên máy tính")
        s.type("/trí"); s.tap("/trí nhớ"); assertEquals("assistant", MainActivity.showing) // it still knows the words
    }

    @Test fun silentComputerDoesNotLoadForever() {
        fun words(heard: Long, now: Long) = missing(Computer(0, heard, "", 0, -1, false), 1000, now, true).title
        assertEquals("Đang hỏi máy tính…", words(0, 2000))
        assertEquals("Máy tính chưa trả lời", words(0, 60_000))
        assertEquals("Máy tính cần bản mới", words(5000, 60_000))
    }

    @Test fun cardNamesItsHelperAndWorkIsAKindLikeOthers() {
        val s = open("team", team())
        val card = J("type" to "card", "task" to 5, "rev" to 1, "copy" to "", "chat" to "", "thread" to "", "mine" to true, "channel" to "phone", "from" to "bạn", "status" to "waiting", "kind" to "work",
            "heading" to "📄 Đã có kết quả", "title" to "So sánh máy in", "body" to "KẾT QUẢ\nNên mua loại laser.", "buttons" to JSONArray(listOf(JSONArray(listOf("close", "Kết thúc việc")))))
        s.store.apply(card)
        s.a.open(null); s.has("Cần bạn quyết · 1", "So sánh máy in", "Đã có kết quả · Bạn giao")
        s.store.apply(JSONObject("$card").put("rev", 2).put("helper", "Nghiên cứu"))
        s.has("Đã có kết quả · Nghiên cứu · Bạn giao")
        s.a.open("task:5"); s.has("Đã có kết quả · Nghiên cứu", "Kết quả", "Trả lời", "Kết thúc việc")
        assertNull(s.store.apply(J("type" to "something_new", "items" to 3)))
        s.store.apply(J("type" to "helpers")); s.a.open("team"); s.has("Trực tin nhắn") // a broken list does not empty the screen
    }

    @Test fun upgradeFromVersion8KeepsEverything() {
        val s = Store.get(RuntimeEnvironment.getApplication())
        Day.fill(s)
        val (tasks, words) = s.tasks().size to s.messages("assistant").size
        s.writableDatabase.apply { execSQL("DROP TABLE lists"); execSQL("DROP TABLE wants"); version = 8 }
        s.close(); fresh()
        val new = Store.get(RuntimeEnvironment.getApplication())
        assertEquals(9, new.writableDatabase.version)
        assertEquals(tasks, new.tasks().size); assertEquals(words, new.messages("assistant").size)
        assertNull(new.team.helpers()); new.apply(team()); assertEquals(2, new.team.helpers()!!.size)
        assertTrue(new.needsSync())
    }

    @Test fun changeCutOffByTheEndOfTheAppIsNotLost() {
        val s = Store.get(RuntimeEnvironment.getApplication())
        s.team.add(J("type" to "memory_save", "id" to 0, "text" to "x"))
        s.close(); fresh()
        assertEquals(Tap.Stage.FAILED, Store.get(RuntimeEnvironment.getApplication()).team.wants("memory").single().stage(0))
    }
}

/** Draws them to build/shots. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TeamShotsTest {
    private fun shots(name: String, qualifiers: String, scale: Float = 1f) {
        RuntimeEnvironment.setQualifiers(qualifiers); RuntimeEnvironment.setFontScale(scale)
        ShadowDialog.reset(); fresh()
        val s = Screen()
        fun shot(n: String) {
            s.shot("$name-50-$n")
            all(s.a.window.decorView).filter { it.hasOnClickListeners() && it.isShown && it.width > 0 }.forEach { v ->
                assertTrue("${all(v).filterIsInstance<TextView>().map { it.text }} is ${v.width}x${v.height}", v.height >= s.a.dp(48) - 1 && v.width >= s.a.dp(48) - 1)
            }
        }
        fun dialog(n: String) = s.shot("$name-50-$n", ShadowDialog.getLatestDialog().window!!.decorView)
        s.store.pair(CODE); s.store.needsSync(); s.store.online = true
        s.store.apply(J("type" to "pong", "version" to "0.4.2", "running" to 0, "left" to 99))
        s.a.open(null); shot("1-lan-dau")
        s.a.open("team"); shot("2-ban-cu")
        Day.fill(s.store)
        s.store.apply(J("type" to "pong", "version" to "0.5.0", "running" to 0, "left" to 99))
        s.store.apply(team(OWN)); s.store.apply(memory())
        s.a.open(null); s.list.scrollToPosition(s.list.adapter!!.itemCount - 1); shot("3-viec")
        s.a.open("team"); shot("4-doi")
        s.tap("Nghiên cứu"); dialog("5-sua"); s.tap("Thôi")
        s.a.change(J("type" to "helper_save", "id" to 0, "name" to "Viết lách", "job" to "Viết email, bài đăng, thư mời", "on" to true)); s.settle(); Outbox.fail()
        s.a.change(J("type" to "helper_drop", "id" to 3)); s.settle()
        shot("6-doi-cho")
        s.a.open("memory"); shot("7-tri-nho")
        s.list.scrollToPosition(s.list.adapter!!.itemCount - 1); shot("8-context")
        val long = "KẾT QUẢ\n## Nên mua máy nào\n\nVới văn phòng **10 người**, nên chọn máy laser đen trắng có in hai mặt.\n\n| Loại | Giá | Hợp với |\n|---|---|---|\n| Laser | 4 triệu | in nhiều chữ |\n| Phun | 3 triệu | in ảnh |\n\n" +
            (1..6).joinToString("\n") { "- Lý do $it: mực dùng được lâu hơn, ít phải bảo trì và có sẵn linh kiện ở Việt Nam" } + "\n\nNguồn: https://example.com/may-in"
        s.store.apply(J("type" to "card", "task" to 30, "rev" to 1, "copy" to "", "chat" to "", "thread" to "", "mine" to true, "channel" to "phone", "from" to "bạn", "status" to "waiting", "kind" to "work", "helper" to "Nghiên cứu",
            "heading" to "📄 Đã có kết quả", "title" to "Tìm hiểu nên mua máy in nào cho văn phòng", "body" to long, "buttons" to JSONArray(listOf(JSONArray(listOf("close", "Kết thúc việc"))))))
        s.a.open("task:30"); shot("9-ket-qua")
    }
    @Test fun dark() = shots("toi", "w411dp-h891dp-night-420dpi")
    @Test fun light() = shots("sang", "w411dp-h891dp-notnight-420dpi")
    @Test fun bigText() = shots("chu-to", "w360dp-h640dp-notnight-xhdpi", 1.3f)
}
