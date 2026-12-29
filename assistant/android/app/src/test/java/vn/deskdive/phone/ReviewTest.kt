package vn.deskdive.phone

import android.app.NotificationManager
import android.os.Looper
import android.provider.Settings
import android.view.View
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
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** What an independent review found wrong before 0.3, one test for each. Instrumented, so that the app runs on the clock that is moved here. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 35], qualifiers = "w411dp-h2000dp", instrumentedPackages = ["vn.deskdive.phone"])
class ReviewTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val notes get() = app.getSystemService(NotificationManager::class.java)
    private val relay = FakeRelay()
    private val person = "Lê Văn Trọng"
    private val lan = "Nguyễn Thị Ngân Hà"

    @Before fun start() {
        ShadowDialog.reset(); fresh()
        ShadowSystemClock.advanceBy(Duration.ofMillis(java.time.Instant.now().toEpochMilli() - now()))
    }
    @After fun end() = relay.close()

    private fun now() = android.os.SystemClock.uptimeMillis()

    private fun day() = Screen().also { Day.fill(it.store); it.settle() }
    private fun net(on: Boolean) = app.getSharedPreferences("link", 0).edit().putString("relay", if (on) relay.url else "https://relay.invalid").commit()
    /** Lets everything that waits go to the relay, and tells what came there. */
    private fun sent(s: Screen, type: String): List<JSONObject> {
        net(true); s.settle(); Outbox.fail(); s.settle()
        val key = Key(ByteArray(32) { 7 })
        return relay.posts.map { JSONObject(key.open(Key.TO_PC, it)!!) }.filter { it.getString("type") == type }
    }
    private fun wait(s: Screen, ms: Long) { s.settle(); ShadowSystemClock.advanceBy(Duration.ofMillis(ms)); s.settle() }
    private fun view(root: View, label: String) = all(root).first { it is TextView && it.text.toString() == label && it.isShown }
    private fun field() = all(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<EditText>().first()
    private fun cid(s: Screen) = s.store.readableDatabase.rawQuery("SELECT cid FROM msgs ORDER BY id DESC LIMIT 1", null).use { it.moveToFirst(); it.getString(0) }
    private fun again(card: Task, vararg p: Pair<String, Any>) = JSONObject(card.json.toString()).apply { p.forEach { put(it.first, it.second) } }

    // ---- defects ----

    @Test fun aSecondTapDoesNotSendTwice() {
        val s = day()
        s.a.open("chat:$person"); s.type("Alo"); s.tap("Gửi")
        val made = now()
        Outbox.fail(); s.settle()
        val first = cid(s)
        ShadowSystemClock.advanceBy(Duration.ofMinutes(10))
        view(s.list, "Gửi lại").let { it.performClick(); it.performClick() }
        val one = sent(s, "send").single()
        // It never left, so it is still the same message, made when it was made.
        assertEquals(first, one.getString("id"))
        assertEquals(made.toDouble(), one.getLong("at").toDouble(), 5_000.0)
        s.store.apply(J("type" to "fail", "cid" to first, "chat" to person, "error" to "máy đang khoá"))
        s.tap("Gửi lại")
        val two = sent(s, "send").last()
        assertNotEquals(first, two.getString("id"))
        assertTrue(two.getLong("at") > made + 500_000)
        assertEquals(1, s.store.messages("chat:$person").count { it.text == "Alo" })
    }

    @Test fun aReasonIsNeverSentAsText() {
        val s = day()
        s.a.open("chat:$person"); s.settle()
        s.store.put("chat:$person", "wait", "Alo", cid = "c1")
        s.store.apply(J("type" to "fail", "cid" to "c1", "chat" to person, "error" to "không có mạng", "local" to true))
        s.store.apply(J("type" to "fail", "cid" to "c1", "chat" to person, "error" to "đã chờ 4 giờ"))
        s.has("Chưa gửi được, đã chờ 4 giờ")
        s.tap("Gửi lại")
        assertEquals(listOf("Alo"), sent(s, "send").map { it.getString("text") })
    }

    @Test fun aCardThatChangesUnderTheFingerIsNotApproved() {
        val s = day()
        s.a.open("task:11"); s.settle()
        s.store.apply(again(s.store.task(11)!!, "rev" to 4, "body" to "SẼ GỬI CHO x\nKhác hẳn", "copy" to "Khác hẳn"))
        s.has("Khác hẳn")
        generateSequence(view(s.list, "Gửi qua Slack")) { it.parent as? View }.takeWhile { it !== s.list }.forEach { it.performClick() }
        assertEquals(0, sent(s, "action").size)
        s.has("Nội dung vừa đổi")
        wait(s, 1100)
        s.tap("Gửi qua Slack")
        assertEquals(listOf(4), sent(s, "action").map { it.getInt("rev") })
        wait(s, 20_000)
        s.lacks("Nội dung vừa đổi")
    }

    @Test fun aMessageThatDidNotGoOutIsNotCalledChanged() {
        val s = day()
        s.a.open("task:11"); s.settle()
        val t = s.store.task(11)!!
        s.store.apply(again(t, "rev" to 4, "status" to "fixing", "body" to "TÓM TẮT\nMinh cần biết", "buttons" to JSONArray()))
        s.settle()
        s.store.apply(again(t, "rev" to 5, "heading" to "⚠️ Chưa gửi được", "body" to t.json.getString("body") + "\n\n⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC\nđang có chữ bạn gõ dở"))
        s.has("Chưa gửi được", "đang có chữ bạn gõ dở", "Gửi qua Slack")
        s.lacks("Nội dung vừa đổi")
    }

    @Test fun fewLeftOnTheRelayDoesNotMatterWhenTheComputerIsReachedDirectly() {
        val s = day()
        s.store.apply(J("type" to "pong", "version" to "0.4.1", "running" to 0, "left" to 0))
        s.has("chỉ còn 0 lượt")
        s.store.near = true
        s.a.open("task:11")
        s.lacks("chỉ còn 0 lượt")
    }

    @Test fun anEditedAnswerSettlesItsTask() {
        val s = day()
        s.a.open("chat:$lan"); s.type("đang gõ dở")
        s.tap("Sửa câu này rồi gửi")
        s.type("Câu của tôi"); s.tap("Gửi")
        val j = sent(s, "send").single()
        assertEquals("Câu của tôi", j.getString("text"))
        assertEquals(listOf<Any?>(10, 3, lan), listOf(j.opt("task"), j.opt("rev"), j.opt("chat")))
        assertEquals("đang gõ dở", s.input.text.toString())
        s.has("Đã gửi lựa chọn")
        // The computer could not: the choices are open again.
        s.store.apply(J("type" to "fail", "cid" to j.getString("id"), "chat" to lan, "error" to "máy đang khoá"))
        s.has("Gửi qua Slack")
    }

    @Test fun newYearIsNotADayWithoutMessages() {
        val s = day()
        val year = java.util.Calendar.getInstance().apply { set(get(java.util.Calendar.YEAR) + 1, 0, 1, 10, 0) }
        ShadowSystemClock.advanceBy(Duration.ofMillis(year.timeInMillis - now()))
        s.a.load()
        s.lacks("Hết lượt")
    }

    @Test fun aSilentPersonStaysAPersonAndASwitchThatIsOnIsInReach() {
        val s = day()
        s.store.apply(J("type" to "chat", "chat" to person, "auto" to true, "direct" to false))
        s.a.open("chat:$person")
        s.has("Chat riêng", "Tự trả lời: bật")
        s.store.apply(J("type" to "chat", "chat" to "#release", "auto" to true, "direct" to false))
        s.a.open("chat:#release")
        s.has("Kênh, nhóm chỉ xem")
        s.tap("Tự trả lời: bật")
        assertEquals(listOf(false), sent(s, "auto").map { it.getBoolean("on") })
    }

    @Test fun workThatIsNotGoingOnIsNotShownAsSuch() {
        val s = day()
        s.tap("Claude"); s.tap("Phiên mới"); s.tap("deskdive")
        field().setText("Làm gì đó"); s.tap("Chạy")
        s.has("Chờ máy tính nhận")
        s.store.apply(J("type" to "session_msg", "sid" to MainActivity.showing!!.drop(8), "how" to "note", "text" to "Không có thư mục D:\\x"))
        s.has("Không có thư mục")
        s.lacks("Đang làm"); s.lacks("Chờ máy tính nhận")
        // One that runs in VS Code: nobody tells the phone when it ends.
        s.store.apply(J("type" to "sessions", "folders" to JSONArray(), "items" to JSONArray().put(J("sid" to "v", "name" to "Của VS Code", "cwd" to "D:\\x", "live" to true, "forked" to false, "busy" to true))))
        s.a.open("session:v")
        s.has("Đang làm")
        assertEquals(0, sent(s, "watch").count { it.optString("sid") == "v" })
        wait(s, 6 * 60_000)
        s.lacks("Đang làm")
        s.a.open(null); s.has("đang chạy lúc")
    }

    @Test fun aSyncThatDidNotLeaveIsAskedAgain() {
        Screen().store.pair(CODE)
        fresh()
        val s = Screen()
        Outbox.fail(); s.settle()
        s.run.pause().stop().start().resume()
        assertEquals(1, sent(s, "sync").size)
        s.run.pause().stop().start().resume()
        assertEquals(1, sent(s, "sync").size)
    }

    @Test fun endingIsOfferedAgainWhenTheComputerSaysSo() {
        val s = day()
        s.a.open("task:12"); s.tap("Dừng"); s.tap("Dừng và kết thúc")
        assertFalse("Kết thúc" in s.texts())
        ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
        s.store.apply(J("type" to "text", "task" to 12, "title" to "x", "text" to "Tôi đang gửi tin dở, vài giây nữa bạn bấm lại nhé."))
        s.settle()
        assertTrue(s.texts().containsAll(listOf("Dừng", "Kết thúc")))
    }

    @Test fun comingBackClearsTheNotificationOfWhatIsOpen() {
        val s = day()
        s.a.open("task:11"); s.settle()
        s.run.pause().stop()
        val n = Notifier(app).apply { channels() }
        val key = s.store.key!!
        s.store.receive(key, "z", key.seal(Key.TO_PHONE, again(s.store.task(11)!!, "rev" to 9).toString()).single())
        n.flush()
        assertTrue(notes.activeNotifications.any { it.tag == "task:11" })
        s.run.start().resume(); s.settle()
        assertFalse(notes.activeNotifications.any { it.tag == "task:11" })
    }

    @Test fun anApprovalSentAgainKeepsItsName() {
        val s = day()
        Notifier(app).apply { channels() }.act("task:11", "Gửi qua Slack", J("id" to "q1", "type" to "action", "task" to 11, "rev" to 3, "action" to "send"))
        val button = notes.activeNotifications.single { it.tag == "task:11" }.notification.actions.single { it.title == "Gửi lại" }
        net(true)
        ActionReceiver().onReceive(app, shadowOf(button.actionIntent).savedIntent)
        val end = System.nanoTime() + 8_000_000_000
        while (relay.posts.isEmpty()) { assertTrue(System.nanoTime() < end); Thread.sleep(10) }
        s.a.open("task:11")
        s.has("Bạn chọn: Gửi qua Slack")
        s.lacks("Bạn chọn: Gửi lại")
        assertEquals(listOf("q1"), sent(s, "action").map { it.getString("id") })
    }

    @Test fun commandsLeaveTypedWordsAlone() {
        val s = day()
        s.a.open("chat:$person"); s.type("một câu rất dài")
        s.tap("Lệnh")
        s.has("/tóm tắt")
        assertEquals("một câu rất dài", s.input.text.toString())
        @Suppress("DEPRECATION") s.a.onBackPressed()
        s.lacks("/tóm tắt")
        assertEquals("một câu rất dài" to "chat:$person", s.input.text.toString() to MainActivity.showing)
        s.tap("Lệnh"); s.tap("/tải lại")
        assertEquals("một câu rất dài", s.input.text.toString())
    }

    @Test fun theFirstPromptIsNotLost() {
        val s = day()
        s.tap("Claude"); s.tap("Phiên mới"); s.tap("deskdive")
        field().setText("Sửa lỗi in tem")
        s.run.recreate()
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue(ShadowDialog.getLatestDialog().isShowing)
        assertEquals("Sửa lỗi in tem", field().text.toString())
        ShadowDialog.getLatestDialog().cancel()
        val t = run { shadowOf(Looper.getMainLooper()).idle(); s.run.get() }
        all(t.window.decorView).first { it is TextView && it.text.toString() == "Phiên mới" }.performClick()
        fun inDialog(label: String) = generateSequence(all(ShadowDialog.getLatestDialog().window!!.decorView).first { it is TextView && it.text.toString() == label }) { it.parent as? View }.first { it.hasOnClickListeners() }
        inDialog("deskdive").performClick()
        assertEquals("Sửa lỗi in tem", field().text.toString())
    }

    // ---- experience ----

    @Test fun aThreadReplyCanBeEdited() {
        val s = day()
        s.a.open("task:11"); s.type("hỏi lại đã")
        s.tap("Sửa câu này rồi gửi")
        s.has("Câu bạn sửa sẽ gửi vào thread ở #kho-van")
        assertTrue(s.input.text.startsWith("Chạy được em nhé."))
        s.tap("Bỏ sửa")
        assertEquals("hỏi lại đã", s.input.text.toString())
        s.lacks("Câu bạn sửa")
        s.tap("Sửa câu này rồi gửi"); s.type("Chạy được nhé")
        s.tap("Gửi")
        assertEquals(listOf("11 3 #kho-van Chạy được nhé"), sent(s, "send").map { "${it.opt("task")} ${it.opt("rev")} ${it.opt("chat")} ${it.opt("text")}" })
        assertEquals(0, sent(s, "text").size)
    }

    @Test fun aChannelOpensOnWhatIsNew() {
        val s = day()
        s.a.open("chat:#kho-van")
        s.has("@Tâm bản 2.14", "Kênh, nhóm chỉ xem")
        s.settle()
        assertEquals(0, s.store.chats("#kho-van").single().unread)
        s.a.open(null); s.a.open("chat:#kho-van")
        s.has("Bật thread nào")
        s.store.apply(J("type" to "msg", "mid" to 900, "chat" to "#kho-van", "how" to "in", "text" to "Minh Do: xong chưa", "at" to now(), "direct" to false))
        s.has("(1 mới)")
        assertEquals(1, s.store.chats("#kho-van").single().unread)
        s.tap("Tin nhắn · 2 (1 mới)")
        s.has("xong chưa")
        s.settle()
        assertEquals(0, s.store.chats("#kho-van").single().unread)
    }

    @Test fun aThreadOpensByItselfAndLeavesTheOthersUnread() {
        val s = day()
        val chat = "#kho-van"
        fun unread() = s.store.chats(chat).single().unread
        fun msg(mid: Int, thread: String, text: String, how: String = "in") = J("type" to "msg", "mid" to mid, "chat" to chat, "how" to how, "text" to text, "at" to now() + mid, "direct" to false, "thread" to thread)
        s.store.read(chat)
        s.store.apply(msg(901, "C1:1.7", "Minh Do: kẹt giấy rồi")); s.store.apply(msg(902, "C1:1.9", "Lan Vu: đồng ý")); s.store.apply(msg(903, "", "Minh Do: tin lạc"))
        s.a.open("chat:$chat", 0)
        s.has("1 tin mới", "(3 mới)")
        s.tap("Lỗi in tem ở kho Củ Chi, ai rảnh xem với")
        s.has("kẹt giấy rồi", "Tự trả lời thread này: tắt")
        s.lacks("đồng ý"); s.lacks("tin lạc")
        assertEquals(2, unread())
        // News of the open thread is read at once and does not ring; news of another does.
        Notifier(app).channels()
        assertNull(Notifier.level(s.store, s.store.apply(msg(904, "C1:1.7", "Minh Do: xong rồi"))!!))
        assertEquals("chat", Notifier.level(s.store, s.store.apply(msg(905, "C1:1.9", "Lan Vu: chốt"))!!))
        s.has("xong rồi")
        assertEquals(3, unread())
        s.store.apply(msg(906, "C1:1.7", "cảm ơn em", "auto"))
        assertEquals(3, unread())
        s.tap("Tự trả lời thread này: tắt"); s.tap("Bật")
        assertEquals(listOf("C1:1.7"), sent(s, "auto_thread").map { it.getString("key") })
        s.tap("Quay lại")
        s.has("Bật thread nào", "2 tin mới")
        s.tap("Lỗi in tem ở kho Củ Chi, ai rảnh xem với"); s.tap("Cả kênh")
        s.has("kẹt giấy rồi", "đồng ý", "tin lạc")
        s.settle()
        assertEquals(0, unread())
        assertEquals(0, s.store.threads(chat).sumOf { it.unread })
        // One that was stored before its thread was known finds its place, and is not new again.
        s.store.apply(msg(903, "C1:1.7", "Minh Do: tin lạc"), old = true)
        s.a.open("thread:C1:1.7")
        s.has("tin lạc")
        s.run.recreate()
        assertEquals("thread:C1:1.7", MainActivity.showing)
    }

    @Test fun foldersAreFetchedWhenThereAreNone() {
        val s = Screen()
        s.store.pair(CODE); s.a.load(); s.settle()
        s.type("/phien"); s.tap("Gửi")
        s.has("Đang lấy danh sách thư mục")
        assertEquals(1, sent(s, "sessions").size)
        wait(s, 45_000)
        s.has("Máy tính chưa gửi danh sách thư mục")
        s.store.apply(J("type" to "sessions", "folders" to JSONArray(listOf("kho-be")), "items" to JSONArray()))
        s.has("kho-be")
        s.lacks("Máy tính chưa gửi danh sách")
    }

    @Test fun aSessionsLogIsFreshDatedAndWithoutDoubles() {
        val s = day()
        s.a.open("session:s1")
        s.has("Hôm nay")
        assertEquals(1, sent(s, "session_log").size)
        s.a.open(null); s.a.open("session:s1")
        assertEquals(1, sent(s, "session_log").size)
        wait(s, 61_000)
        s.a.open(null); s.a.open("session:s1")
        assertEquals(2, sent(s, "session_log").size)
        val old = now() - 86_400_000L
        val log = J("type" to "session_log", "sid" to "s1", "lines" to JSONArray(listOf(J("how" to "claude", "text" to "Nói trên máy tính", "at" to old),
            J("how" to "me", "text" to "Gộp hai API báo cáo tồn kho lại, giữ nguyên đường dẫn cũ"))))
        repeat(2) { s.store.apply(JSONObject(log.toString())) }
        val said = s.store.messages("session:s1").map { it.text }
        assertEquals(1, said.count { it == "Nói trên máy tính" })
        assertEquals(1, said.count { it.startsWith("Gộp hai API") })
        s.has(java.text.SimpleDateFormat("dd/MM", java.util.Locale.ROOT).format(old))
    }

    @Test fun whatWaitsSaysWhatItWaitsFor() {
        val s = day()
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 0, "left" to 90, "locked" to true))
        s.a.open("chat:$person")
        s.lacks("Máy tính đang khoá (")
        s.type("Alo"); s.tap("Gửi")
        s.has("Máy tính đang khoá (")
        wait(s, 6 * 60_000)
        wait(s, 30_000)
        assertTrue(sent(s, "ping").isNotEmpty())
        s.has("Máy tính không trả lời từ")
        s.a.open(null)
        s.type("/tải lại"); s.tap("Gửi")
        wait(s, 45_000)
        s.has("Máy tính chưa trả lời lần tải lại lúc")
        val key = s.store.key!!
        s.store.receive(key, "y", key.seal(Key.TO_PHONE, J("type" to "batch", "old" to true, "items" to JSONArray()).toString()).single())
        s.lacks("Máy tính chưa trả lời lần tải lại")
    }

    @Test fun aWaitingMessageCanBeTakenBack() {
        val s = day()
        s.a.open("chat:$person"); s.type("Alo"); s.tap("Gửi")
        s.tap("Huỷ gửi")
        s.has("Đang huỷ…")
        val id = sent(s, "send").single().getString("id")
        assertEquals(listOf(id), sent(s, "cancel").map { it.getString("cid") })
        s.store.apply(J("type" to "fail", "cid" to id, "chat" to person, "error" to "đã huỷ"))
        s.has("Bạn đã huỷ, chưa gửi", "Gửi lại")
        s.lacks("Đang huỷ…")
        s.tap("Gửi lại")
        s.has("Chờ máy tính gửi", "Huỷ gửi")
        assertNotEquals(id, sent(s, "send").last().getString("id"))
    }

    @Test fun notificationsThatAreOffAreMentioned() {
        val s = day()
        s.lacks("Thông báo đang tắt")
        shadowOf(notes).setNotificationsEnabled(false)
        s.run.pause().resume()
        s.has("Thông báo đang tắt")
        s.tap("Mở cài đặt thông báo")
        assertEquals(Settings.ACTION_APP_NOTIFICATION_SETTINGS, generateSequence { shadowOf(s.a).nextStartedActivity }.last().action)
        shadowOf(notes).setNotificationsEnabled(true)
        s.run.pause().resume()
        s.lacks("Thông báo đang tắt")
    }

    @Test fun aNewSessionSaysPlainlyWhatClaudeMayDo() {
        val s = day()
        s.tap("Claude"); s.tap("Phiên mới"); s.tap("deskdive")
        s.has("Claude tự đọc, sửa file và chạy lệnh trong thư mục này, không hỏi bạn từng bước")
        s.lacks("config.toml"); s.lacks("session_mode")
    }
}
