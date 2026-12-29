package vn.deskdive.phone

import android.app.Activity
import android.content.Intent
import android.text.Spanned
import android.text.style.URLSpan
import com.journeyapps.barcodescanner.CaptureActivity
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog

/** Opens the real screens, so a missing class or resource fails here and not on the phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 35], qualifiers = "w411dp-h2000dp")
class ScreensTest {
    @Before fun start() { ShadowDialog.reset(); fresh() }

    private fun day() = Screen().also { Day.fill(it.store); it.settle() }

    @Test fun scanPairsThenFillsTheScreen() {
        val s = Screen()
        s.tap("Quét mã ghép")
        val asked = shadowOf(s.a).nextStartedActivityForResult
        assertTrue(asked.intent.component!!.className.endsWith("CaptureActivity"))
        Robolectric.buildActivity(CaptureActivity::class.java, asked.intent).setup().pause().stop().destroy()
        shadowOf(s.a).receiveResult(asked.intent, Activity.RESULT_OK, Intent().putExtra("SCAN_RESULT", CODE).putExtra("SCAN_RESULT_FORMAT", "QR_CODE"))
        assertNotNull(s.store.key)
        s.store.online = true
        s.has("Đang lấy dữ liệu từ máy tính…", "Việc")
        s.run.pause().stop().destroy()
    }

    @Test fun firstScreenSaysWhatNeedsTheOwner() {
        val s = day()
        s.has("Cần bạn quyết · 2", "Đơn 48213 bị trừ kho hai lần", "Việc khác", "2 đang làm", "Máy tính trả lời lúc", "Việc · 2")
        s.lacks("Gộp API báo cáo tồn kho")
        s.tap("Xem việc khác"); s.has("Đang làm · 2", "Gộp API báo cáo tồn kho")
        s.tap("Ẩn việc khác"); s.lacks("Gộp API báo cáo tồn kho")
        s.store.apply(J("type" to "open", "tasks" to JSONArray()))
        s.has("Không có gì cần bạn quyết.")
    }

    @Test fun computerIsNeverCalledAliveWithoutAnAnswer() {
        Screen().store.pair(CODE)
        fresh()
        val s = Screen()
        s.store.online = true
        s.lacks("Máy tính trả lời")
        s.store.apply(J("type" to "status", "text" to "x"))
        s.lacks("Máy tính trả lời")
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 0, "left" to 9))
        s.has("Máy tính trả lời lúc", "chỉ còn 9 lượt gửi")
    }

    @Test fun lockedComputerIsShownPlainly() {
        val s = day()
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 0, "left" to 99, "locked" to true))
        s.has("Máy tính đang khoá · trả lời")
        s.tap("DeskDive")
        s.has("chưa gõ được tin vào Slack")
        s.tap("Thôi")
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 0, "left" to 99, "locked" to false))
        s.lacks("đang khoá")
    }

    @Test fun elapsedTimeIsTheComputersAndNeverNegative() {
        val s = day()
        fun clock() = s.apply { settle() }.let { all(it.list).filterIsInstance<android.widget.Chronometer>().single() }
            .let { (android.os.SystemClock.elapsedRealtime() - it.base) / 1000 }
        fun card(rev: Int, vararg p: Pair<String, Any>) = s.store.apply(J("type" to "card", "task" to 12, "rev" to rev, "status" to "fixing", "heading" to "Đang làm", "title" to "x", *p))
        s.a.open("task:12")
        card(4, "since" to System.currentTimeMillis() - 600_000)
        assertTrue("${clock()}", clock() in 595..605)
        card(5, "since" to System.currentTimeMillis() + 7_200_000)
        assertTrue("${clock()}", clock() in 0..5)
        card(6)
        assertTrue("${clock()}", clock() in 0..5)
        s.a.open("session:s1")
        assertTrue("${clock()}", clock() in 125..145) // not said: since the last prompt
        s.store.apply(J("type" to "session_busy", "sid" to "s1", "busy" to true, "since" to System.currentTimeMillis() - 1_000_000))
        assertTrue("${clock()}", clock() in 995..1010)
    }

    /** The test runner reads the manifest without this flag, so it is copied from there by hand. */
    private fun newBack() {
        if (android.os.Build.VERSION.SDK_INT < 33) return
        assertTrue(java.io.File("src/main/AndroidManifest.xml").readText().contains("android:enableOnBackInvokedCallback=\"true\""))
        val app = RuntimeEnvironment.getApplication().applicationInfo
        app.javaClass.getMethod("setEnableOnBackInvokedCallback", Boolean::class.java).invoke(app, true)
    }

    /** What the system calls when the owner goes back: the newest callback from Android 13, the old method before. */
    private fun goBack(a: Activity, asks: android.app.Dialog? = null) {
        @Suppress("DEPRECATION")
        if (android.os.Build.VERSION.SDK_INT < 33) return if (asks == null) a.onBackPressed() else asks.onBackPressed()
        val proxy = (asks?.window ?: a.window).onBackInvokedDispatcher
        val real = proxy.javaClass.getDeclaredField("mActualDispatcher").apply { isAccessible = true }.get(proxy)!!
        val top = real.javaClass.getMethod("getTopCallback").invoke(real) as android.window.OnBackInvokedCallback?
        assertNotNull("the system would not go back at all", top)
        top!!.onBackInvoked()
    }

    @Test @Config(sdk = [26, 29, 33, 34, 35]) fun backGoesOneStepAtATime() {
        newBack()
        val s = day()
        s.tap("Slack")
        s.tap("Lê Văn Trọng")
        s.type("/")
        s.has("/tóm tắt")
        goBack(s.a); s.lacks("/tóm tắt")
        assertEquals("chat:Lê Văn Trọng", MainActivity.showing)
        s.tap("Tự trả lời: tắt")
        val asks = ShadowDialog.getLatestDialog()
        goBack(s.a, asks)
        assertFalse(asks.isShowing)
        assertEquals("chat:Lê Văn Trọng", MainActivity.showing)
        goBack(s.a); s.has("Tự trả lời mọi chat riêng")
        goBack(s.a); s.has("Cần bạn quyết · 2")
        assertFalse(s.a.isFinishing)
        // On the first screen Android 13 and later does it by itself, with its own animation.
        if (android.os.Build.VERSION.SDK_INT >= 33) assertNull(MainActivity::class.java.getDeclaredField("caught").apply { isAccessible = true }.get(s.a))
        else { goBack(s.a); assertTrue(s.a.isFinishing) }
    }

    @Test @Config(sdk = [26, 29, 33, 34, 35]) fun backFromANotificationAndAfterARestart() {
        newBack()
        Store.get(RuntimeEnvironment.getApplication()).pair(CODE)
        val s = Screen("chat:Ny Le")
        s.run.recreate()
        assertEquals("chat:Ny Le", MainActivity.showing)
        goBack(s.run.get())
        assertEquals("", MainActivity.showing)
    }

    @Test fun approvalShowsTheWholeTextFirst() {
        val s = day()
        s.tap("Đơn 48213 bị trừ kho hai lần")
        s.has("Kế hoạch", "SELECT … FOR UPDATE", "Sẽ gửi cho Nguyễn Thị Ngân Hà", "tối nay lên bản vá nhé.", "Duyệt, làm đi", "Sửa bằng lời", "Kết thúc việc")
        s.tap("Duyệt, làm đi")
        s.has("Bạn chọn: Duyệt, làm đi", "chờ máy tính nhận")
        s.lacks("Sửa bằng lời")
        Outbox.fail()
        s.has("Chưa gửi được: Duyệt, làm đi", "Sửa bằng lời") // the choices are back
    }

    @Test fun aChatOffersOnlyWhatItShows() {
        val s = day()
        s.a.open("chat:Nguyễn Thị Ngân Hà")
        s.has("tối nay lên bản vá nhé.", "Gửi qua Slack", "Trợ lý tự trả lời", "Tự trả lời: bật")
        s.lacks("Duyệt, làm đi")
        for ((i, by) in listOf("ok", "me", "").withIndex()) s.store.apply(J("type" to "msg", "mid" to 950 + i, "chat" to "Nguyễn Thị Ngân Hà", "how" to "me", "by" to by, "text" to "câu $i", "at" to System.currentTimeMillis() + i, "direct" to true))
        s.settle()
        s.has("câu 0", "Trợ lý soạn, bạn duyệt", "câu 1", "Bạn viết", "câu 2")
        s.tap("Sửa câu này rồi gửi")
        assertEquals("Đã tìm ra lỗi rồi em, anh đang sửa, tối nay lên bản vá nhé.", s.input.text.toString())
    }

    @Test fun endingAsksOnlyWhileWorkIsRunning() {
        val s = day()
        s.hold("Hỏi bản 2.14 có chạy với máy quét cũ không")
        s.tap("Kết thúc việc")
        s.settle()
        assertFalse(ShadowDialog.getLatestDialog().isShowing)
        assertTrue(s.store.messages("task:11").any { it.text.startsWith("❯ Kết thúc việc") })
        s.tap("Xem việc khác"); s.tap("Xem lỗi tồn kho lệch ở kho-fe")
        s.tap("Dừng")
        s.has("Dừng và kết thúc việc này?")
        s.tap("Thôi")
        assertFalse(s.store.messages("task:12").any { it.text.startsWith("❯ Kết thúc") })
    }

    @Test fun threadsAreChosenOneByOne() {
        val s = day()
        s.tap("Slack")
        s.has("Thread đang tự trả lời · 1", "1 thread tự trả lời")
        s.tap("#kho-van")
        s.tap("Thread · 3")
        s.has("Lỗi in tem ở kho Củ Chi, ai rảnh xem với")
        s.tap("Tự trả lời: Lỗi in tem ở kho Củ Chi, ai rảnh xem với")
        s.has("Bật tự trả lời thread này?", "bằng tên bạn, không hỏi lại", "DB, log hay sửa code")
        assertFalse(s.store.thread("C1:1.7")!!.auto)
        s.tap("Bật")
        s.has("tự trả lời: đang bật…")
        s.store.apply(J("type" to "thread", "key" to "C1:1.7", "chat" to "#kho-van", "title" to "Lỗi in tem ở kho Củ Chi, ai rảnh xem với", "auto" to true, "at" to System.currentTimeMillis()))
        s.has("tự trả lời: bật")
    }

    @Test fun pushAlwaysAsks() {
        val s = day()
        s.store.apply(J("type" to "card", "task" to 20, "rev" to 1, "heading" to "✅ Đã sửa", "from" to "Lan", "title" to "Sửa xong", "body" to "KẾT QUẢ\nđạt", "copy" to "",
            "chat" to "", "status" to "fixed", "kind" to "fix", "mine" to false, "channel" to "", "thread" to "",
            "buttons" to JSONArray(listOf(JSONArray(listOf("push", "Push nhánh")), JSONArray(listOf("close", "Kết thúc việc"))))))
        s.a.open("task:20")
        fun asks() { s.has("Push nhánh này lên server?"); assertTrue(s.store.messages("task:20").isEmpty()); s.tap("Thôi") }
        s.tap("Push nhánh"); asks()
        s.type("Push đi!"); s.tap("Gửi"); asks()
        s.tap("Push nhánh"); s.tap("Push")
        s.has("Bạn chọn: Push nhánh")
    }

    @Test fun aFailedMessageSaysSoAndGoesAgain() {
        val s = day()
        s.a.open("chat:Lê Văn Trọng")
        s.type("Được em nhé")
        s.tap("Gửi")
        s.has("Được em nhé", "Chờ máy tính gửi")
        Outbox.fail()
        s.has("Chưa gửi được, không có mạng")
        s.tap("Gửi lại")
        s.has("Chờ máy tính gửi")
        s.lacks("Chưa gửi được")
        assertEquals(1, s.texts().count { it == "Được em nhé" })
    }

    @Test fun draftAndPlaceSurviveNewsAndARestart() {
        val s = day()
        s.tap("Slack")
        s.tap("Lê Văn Trọng")
        s.type("đang gõ dở")
        s.store.apply(J("type" to "msg", "mid" to 900, "chat" to "Lê Văn Trọng", "how" to "in", "text" to "gấp anh ơi", "at" to System.currentTimeMillis()))
        s.has("gấp anh ơi")
        assertEquals("đang gõ dở", s.input.text.toString())
        s.a.onBackPressed()
        s.has("Tự trả lời mọi chat riêng")
        assertEquals("", s.input.text.toString())
        s.a.open("chat:Lê Văn Trọng")
        s.settle()
        s.run.recreate()
        val again = s.run.get()
        assertEquals("đang gõ dở", again.findViewById<android.widget.EditText>(R.id.input).text.toString())
        assertEquals("chat:Lê Văn Trọng", MainActivity.showing)
    }

    @Test fun commandsAreFoundWithoutAccents() {
        val s = day()
        s.type("/")
        s.has("/tóm tắt", "/phiên mới", "/trạng thái", "/trí nhớ", "/tải lại", "/tắt mọi tự động")
        s.tap("Gửi")
        assertEquals("/", s.input.text.toString()) // nothing is guessed
        s.type("/tom")
        s.lacks("/trí nhớ")
        s.tap("Gửi")
        assertEquals("assistant", MainActivity.showing)
        assertTrue(s.store.messages("assistant").any { it.how in listOf("me", "fail") && it.text.startsWith("tóm tắt") && it.at > System.currentTimeMillis() - 60_000 })
        s.a.open("session:s3")
        s.type("/compact") // Claude's own command goes to Claude
        s.tap("Gửi")
        assertTrue(s.store.messages("session:s3").any { it.text.startsWith("/compact") })
    }

    @Test fun runningSessionShowsStepsAndStops() {
        val s = day()
        s.tap("Claude")
        s.tap("Gộp API báo cáo tồn kho")
        s.has("Read(src/report/stock.rs)", "Bash(cargo test report)", "Đang làm…", "cách làm tròn", "pub async fn stock_v1")
        s.tap("Dừng")
        s.store.apply(J("type" to "session_busy", "sid" to "s1", "busy" to false))
        s.lacks("Đang làm…")
        s.a.open("task:12")
        s.has("5 bước · xem hết")
        s.lacks("useStock.ts")
        s.tap("5 bước · xem hết")
        s.has("useStock.ts", "5 bước · thu gọn")
    }

    @Test fun newSessionRunsInAFolder() {
        val s = day()
        s.tap("Claude")
        s.tap("Phiên mới")
        s.tap("deskdive")
        all(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<android.widget.EditText>().first().setText("Chạy test")
        s.tap("Chạy")
        s.has("Chạy test", "deskdive")
        assertTrue(MainActivity.showing!!.startsWith("session:"))
    }

    @Test fun hundredsOfRowsKeepTheirPlace() {
        val s = day()
        repeat(400) { s.store.put("session:s3", if (it % 2 == 0) "me" else "claude", "dòng $it", 10_000L + it) }
        s.a.open("session:s3")
        s.has("dòng 399")
        assertTrue(s.list.childCount < 80) // only what fits is a view
        s.list.scrollBy(0, -6000)
        s.settle()
        val before = s.texts().filter { it.startsWith("dòng") }
        assertFalse("dòng 399" in before)
        s.store.put("session:s3", "claude", "tin mới")
        s.settle()
        assertEquals(before, s.texts().filter { it.startsWith("dòng") })
        s.tap("Xuống cuối")
        s.has("tin mới")
    }

    @Test fun markdownIsLightAndHidesNoAddress() {
        val md = Markdown(RuntimeEnvironment.getApplication())
        val b = md.blocks("# Tiêu đề\nchữ **đậm** và `mã` a_b_c 2*3*4\n\n1. một\n2. hai\n\n```\nx = 1\n\ny\n```\n[ngân hàng](https://xau.example/a) (xem https://vn.example/b).\n\n|a|b|\n|-|-|\n|1|2|")
        assertEquals(listOf("Tiêu đề", "chữ đậm và mã a_b_c 2*3*4", "1. một\n2. hai", "x = 1\n\ny", "ngân hàng (https://xau.example/a) (xem https://vn.example/b).", "a  b\n1  2"), b.map { it.text.toString() })
        assertEquals(listOf(false, false, false, true, false, true), b.map { it.code })
        fun links(x: Block) = (x.text as Spanned).getSpans(0, x.text.length, URLSpan::class.java).map { it.url }.toSet()
        assertEquals(setOf("https://xau.example/a", "https://vn.example/b"), links(b[4]))
        assertEquals("**y nguyên** https://a.b/c.", md.plain("**y nguyên** https://a.b/c.").single().text.toString())
        md.blocks("```\nchưa đóng"); md.blocks(""); md.blocks("|"); md.blocks("**")
    }

    @Test fun nothingOfACardIsLost() {
        val (parts, out) = Pages.parts("TÓM TẮT\na\n\nb\n\nPLAN\n1\n\nSẼ GỬI CHO Lan\nok\n\nPLAN\nem", "ok\n\nPLAN\nem")
        assertEquals(listOf("Tóm tắt" to "a\n\nb", "Kế hoạch" to "1"), parts.map { it.label to it.text })
        assertEquals("Sẽ gửi cho Lan" to "ok\n\nPLAN\nem", out!!.label to out.text)
        assertEquals("gì đó lạ", Pages.parts("gì đó lạ", "").first.single().text)
        assertEquals("câu", Pages.parts("NHÃN MỚI\ncâu khác", "câu").second!!.text)
    }

    @Test fun oldDatabaseUpgradesAndAsksForSync() {
        val app = RuntimeEnvironment.getApplication()
        app.getSharedPreferences("link", 0).edit().putString("key", java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32)))
            .putString("relay", "https://relay.invalid").putBoolean("synced", true).commit()
        app.openOrCreateDatabase("chat.db", 0, null).use {
            it.execSQL("CREATE TABLE messages(id INTEGER PRIMARY KEY, at INTEGER, mine INTEGER, json TEXT)")
            it.version = 1
        }
        val store = Store::class.java.getDeclaredConstructor(android.content.Context::class.java).apply { isAccessible = true }.newInstance(app)
        assertTrue(store.needsSync())
        assertFalse(store.needsSync())
        assertEquals(0, store.chats().size)
        store.close()
    }

    @Test fun notificationOpensItsChat() {
        Store.get(RuntimeEnvironment.getApplication()).pair(CODE)
        val s = Screen("chat:Ny Le")
        assertEquals("chat:Ny Le", MainActivity.showing)
        s.run.pause().stop()
        assertNull(MainActivity.showing)
    }

    @Test fun badCodeIsRefused() {
        val store = Store.get(RuntimeEnvironment.getApplication())
        listOf("", "hello", "deskdive1|abc|https://x", "deskdive1|abc|http://x").forEach { assertFalse(store.pair(it)) }
    }

    @Test fun serviceStarts() {
        Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1).destroy()
    }
}
