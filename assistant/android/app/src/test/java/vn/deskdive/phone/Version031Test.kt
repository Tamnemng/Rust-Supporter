package vn.deskdive.phone

import android.app.NotificationManager
import android.graphics.Rect
import android.os.Looper
import android.view.MotionEvent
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
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** What the owner and a review found wrong in 0.3.0, on a screen of a phone's size, with real text layout. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w411dp-h891dp-420dpi", instrumentedPackages = ["vn.deskdive.phone"])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class Version031Test {
    private val app get() = RuntimeEnvironment.getApplication()
    private val notes get() = app.getSystemService(NotificationManager::class.java)
    private val relay = FakeRelay()
    private val key = Key(ByteArray(32) { 7 })
    private val person = "Lê Văn Trọng"
    private val lan = "Nguyễn Thị Ngân Hà"
    private val pr = "bitbucket.org/congtyabc/swa/pull-requests/4379"

    @Before fun start() {
        ShadowDialog.reset(); fresh(); Notifier(app).channels()
        ShadowSystemClock.advanceBy(Duration.ofMillis(java.time.Instant.now().toEpochMilli() - now()))
    }
    @After fun end() = relay.close()

    private fun now() = android.os.SystemClock.uptimeMillis()
    private fun day() = Screen().also { Day.fill(it.store); it.settle() }
    private fun net(on: Boolean) = app.getSharedPreferences("link", 0).edit().putString("relay", if (on) relay.url else "https://relay.invalid").commit()
    private fun sent(s: Screen, type: String): List<JSONObject> {
        net(true); s.settle(); Outbox.fail(); s.settle()
        return relay.posts.map { JSONObject(key.open(Key.TO_PC, it)!!) }.filter { it.getString("type") == type }
    }
    private fun wait(s: Screen, ms: Long) { s.settle(); ShadowSystemClock.advanceBy(Duration.ofMillis(ms)); s.settle() }
    private fun change(s: Screen, id: Int, vararg p: Pair<String, Any>) = s.store.apply(JSONObject(s.store.task(id)!!.json.toString()).apply { p.forEach { put(it.first, it.second) } })
    private fun buttons(vararg b: String) = JSONArray(b.map { JSONArray(listOf(it, mapOf("send" to "Gửi qua Slack", "approve" to "Duyệt, làm đi", "close" to "Kết thúc việc", "push" to "Push nhánh")[it])) })
    private fun view(s: Screen, words: String) = all(s.list).filterIsInstance<TextView>().first { words in it.text && it.isShown }
    /** What is really inside the list's window, not only laid out. */
    private fun seen(s: Screen): List<String> { s.settle(); return all(s.list).filterIsInstance<TextView>().filter { it.isShown && it.getGlobalVisibleRect(Rect()) }.map { it.text.toString() } }
    private fun click(v: View) = generateSequence(v) { it.parent as? View }.first { it.hasOnClickListeners() }.performClick()
    private fun opened() = shadowOf(app).nextStartedActivity?.data?.toString()
    private fun dialog() = all(ShadowDialog.getLatestDialog().window!!.decorView)
    private fun receive(s: Screen, j: JSONObject, time: Long = now() / 1000) = key.seal(Key.TO_PHONE, j.toString()).forEach { s.store.receive(key, "r${n++}", it, time) }
    private var n = 0

    /** Puts a finger on the words, through the whole window as on a phone. */
    private fun touch(s: Screen, words: String, ms: Long = 30, v: TextView = view(s, words), slide: Float = 0f) {
        val i = v.text.indexOf(words) + 1
        val line = v.layout.getLineForOffset(i)
        val at = IntArray(2).also(v::getLocationInWindow)
        val x = at[0] + v.totalPaddingLeft + v.layout.getPrimaryHorizontal(i) + 2
        val y = at[1] + v.totalPaddingTop + (v.layout.getLineTop(line) + v.layout.getLineBottom(line)) / 2f
        val t = now()
        fun put(what: Int, late: Long) = MotionEvent.obtain(t, t + late, what, x, y, 0).let { s.a.window.decorView.dispatchTouchEvent(it); it.recycle() }
        put(MotionEvent.ACTION_DOWN, 0)
        if (slide != 0f) MotionEvent.obtain(t, t + 10, MotionEvent.ACTION_MOVE, x + slide, y, 0).let { s.a.window.decorView.dispatchTouchEvent(it); it.recycle() }
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))
        put(MotionEvent.ACTION_UP, ms)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(400))
    }

    @Test fun aStepThatWaitsForAYesIsAnsweredInTheApp() {
        val s = day()
        change(s, 12, "status" to "asking", "heading" to "🔐 Cần bạn cho phép", "body" to "CÂU HỎI\nBấm phím Enter\nỞ cửa sổ: Ghi chú", "copy" to "", "priority" to 4,
            "buttons" to JSONArray(listOf(JSONArray(listOf("allow:91", "Cho phép")), JSONArray(listOf("deny:91", "Không cho phép")), JSONArray(listOf("close", "Dừng và kết thúc việc")))))
        s.a.open("task:12")
        s.has("Bấm phím Enter", "Ở cửa sổ: Ghi chú", "Cho phép", "Không cho phép")
        s.tap("Cho phép")
        s.has("Bạn chọn: Cho phép")
        s.lacks("Không cho phép")
        assertEquals(listOf("allow:91"), sent(s, "action").map { it.getString("action") })
        // The next step is a new question, also when the task itself did not change.
        change(s, 12, "buttons" to JSONArray(listOf(JSONArray(listOf("allow:92", "Cho phép")), JSONArray(listOf("deny:92", "Không cho phép")))), "body" to "CÂU HỎI\nBấm phím Delete")
        s.has("Bấm phím Delete", "Không cho phép")
        s.lacks("Đã gửi lựa chọn")
    }

    @Test fun theMostUrgentComesFirst() {
        val s = day()
        change(s, 11, "priority" to 3, "title" to "Việc gấp")
        change(s, 10, "priority" to 0, "title" to "Việc thấp")
        s.settle()
        val t = s.texts().filter { it == "Việc gấp" || it == "Việc thấp" }
        assertEquals(listOf("Việc gấp", "Việc thấp"), t)
    }

    // ---- links ----

    @Test fun addressesAreFoundAndFileNamesAreNot() {
        fun found(s: String) = Links.find(s).map { it.second }
        mapOf(
            pr to "https://$pr", "xem congtyabc.atlassian.net/jira/browse/X-1, nhé" to "https://congtyabc.atlassian.net/jira/browse/X-1",
            "PR:($pr)." to "https://$pr", "https://vi.wikipedia.org/wiki/Kho_(hàng)." to "https://vi.wikipedia.org/wiki/Kho_(hàng)", "Https://a.vn/x" to "Https://a.vn/x",
            "http://192.168.1.5:3000/a?b=1&c=2#d" to "http://192.168.1.5:3000/a?b=1&c=2#d", "vào congtyabc.com.vn đi" to "https://congtyabc.com.vn", "demo.kho.dev" to "https://demo.kho.dev",
            "vn.linkedin.com/in/x" to "https://vn.linkedin.com/in/x", "zalo.me/123" to "https://zalo.me/123", "Bitbucket.org/a" to "https://Bitbucket.org/a", "“https://a.vn/b”" to "https://a.vn/b",
        ).forEach { (s, url) -> assertEquals(s, listOf(url), found(s)) }
        listOf("Store.kt", "a.txt", "bugs.md", "congtyabc-wms-75db6ae.apk", "receipt.component.ts:3371", "0.3.1", "2.14", "android/app/src/Store.kt:12", "vn.deskdive.app/.Main", "tam@congtyabc.com",
            "ASP.NET", "System.IO", "socket.io", "a.ts/b.ts", "D:\\work\\x.com", "src/foo.dev/bar", "xong.anh nhé", "của anh.ai đó", "appsettings.dev.json", "javascript:alert(1)", "https://", "file.com.json", "v1.2.3-rc.1")
            .forEach { assertEquals(it, listOf<String>(), found(it)) }
        val md = Markdown(app)
        fun links(s: String) = md.blocks(s).flatMap { b -> Links.of(b.text).map { it.url } }
        assertEquals(listOf("https://$pr"), links("mở [PR này]($pr) xem"))
        assertEquals("PR này ($pr)", md.blocks("[PR này]($pr)").single().text.toString()) // the real address is in sight
        assertEquals(listOf("https://a.vn/x"), links("```\ncurl https://a.vn/x\n```"))
        assertEquals(listOf("https://$pr"), links("| PR |\n|---|\n| $pr |"))
        assertEquals(listOf("https://$pr"), links("**`$pr`**"))
        assertEquals("[Store.kt](android/Store.kt) và [a](javascript:x)", md.blocks("[Store.kt](android/Store.kt) và [a](javascript:x)").single().text.toString())
        assertTrue(links("[Store.kt](Store.kt) [a](javascript:x)").isEmpty())
    }

    @Test fun linksOpenWhereverTheyStand() {
        val s = day()
        s.store.apply(J("type" to "msg", "mid" to 700, "chat" to person, "how" to "in", "text" to "anh duyệt $pr giúp", "at" to now(), "direct" to true))
        s.a.open("chat:$person"); s.settle()
        touch(s, "bitbucket"); assertEquals("https://$pr", opened())
        s.type("ok congtyabc.atlassian.net/jira/browse/X-1"); s.tap("Gửi")
        touch(s, "congtyabc"); assertEquals("https://congtyabc.atlassian.net/jira/browse/X-1", opened())
        touch(s, "ok "); assertNull(opened()) // beside the link
        s.store.put("session:s3", "claude", "Xong: [PR]($pr)"); s.store.put("session:s3", "tool", "WebFetch\thttps://docs.rs/axum và một đoạn rất dài để dòng này gập lại được")
        s.a.open("session:s3"); s.settle()
        touch(s, "PR ("); assertEquals("https://$pr", opened())
        touch(s, "docs.rs"); assertEquals("https://docs.rs/axum", opened())
        change(s, 11, "rev" to 4, "title" to "Xem $pr", "body" to "TÓM TẮT\nỞ jira.kho.vn/browse/A-1\n\nSẼ GỬI CHO x\nđây $pr", "copy" to "đây $pr")
        s.a.open("task:11"); s.settle()
        listOf("Xem $pr" to "https://$pr", "jira.kho" to "https://jira.kho.vn/browse/A-1", "đây $pr" to "https://$pr").forEach { (w, url) ->
            val v = view(s, w); touch(s, w.substringAfter(' ').take(8), v = v); assertEquals(w, url, opened()) }
        s.store.apply(J("type" to "thread", "key" to "C1:1.7", "chat" to "#kho-van", "title" to "Duyệt $pr", "auto" to false, "at" to now()))
        s.a.open("chat:#kho-van", 0); s.settle()
        touch(s, "bitbucket"); assertEquals("https://$pr", opened())
        assertEquals("chat:#kho-van", MainActivity.showing)
        touch(s, "Duyệt "); assertEquals("thread:C1:1.7", MainActivity.showing)
        s.settle(); s.tap("Duyệt $pr"); s.has("Tiêu đề")
    }

    private fun copied() = app.getSystemService(android.content.ClipboardManager::class.java).primaryClip?.getItemAt(0)?.text?.toString()

    /** A finger that rests before it scrolls, or slides sideways, opened "Chép" by itself. */
    @Test fun aFingerThatRestsOrSlidesCopiesNothing() {
        val s = day()
        s.store.put("session:s3", "claude", "Câu trả lời dài để đọc"); s.a.open("session:s3"); s.settle()
        touch(s, "trả lời dài", ms = 600)
        assertNull(s.top()); assertNull(copied())
        touch(s, "trả lời dài", ms = 1500, slide = 60f)
        assertNull(s.top()); assertNull(copied())
        touch(s, "trả lời dài", ms = 900)
        s.has("Chép hết", "Chọn chữ")
    }

    @Test fun aTapOnTheTitleCopiesNothingByItself() {
        val s = day()
        s.a.open("chat:Nguyễn Thị Ngân Hà"); s.settle()
        s.tap("Nguyễn Thị Ngân Hà")
        assertNull(copied()); s.has("Tiêu đề")
        s.tap("Chép")
        assertEquals("Nguyễn Thị Ngân Hà", copied())
    }

    @Test fun aLongPressOnALinkShowsItsAddressAndOpensNothing() {
        val s = day()
        s.store.put("session:s3", "claude", "Xem [ngân hàng]($pr) nhé"); s.a.open("session:s3"); s.settle()
        touch(s, "ngân hàng", ms = 900)
        assertNull(opened())
        s.has("Mở link này?", "https://$pr")
        s.tap("Chép địa chỉ")
        assertEquals("https://$pr", app.getSystemService(android.content.ClipboardManager::class.java).primaryClip!!.getItemAt(0).text)
        ShadowDialog.reset()
        touch(s, "Xem", ms = 900)
        s.has("Chép hết", "Chọn chữ"); s.tap("Chọn chữ")
        assertTrue(dialog().filterIsInstance<TextView>().single { "ngân hàng" in it.text }.isTextSelectable)
        listOf("ftp://a.vn/x", "intent://a.vn/x", "content://x").forEach { s.a.browse(it) }
        assertNull(opened())
    }

    // ---- usage and context ----

    @Test fun usageIsAlwaysInReach() {
        val s = day()
        fun chip() = all(s.a.window.decorView).single { it.contentDescription?.startsWith("Lượt dùng Claude") == true }
        assertEquals("Lượt dùng Claude: chưa biết", chip().contentDescription)
        chip().performClick()
        s.has("bản 0.3.0, chưa xem được lượt dùng"); s.tap("Thôi")
        s.store.apply(J("type" to "pong", "version" to "0.3.1", "running" to 0, "left" to 99))
        s.type("/usage"); s.tap("Gửi")
        s.has("Đang hỏi máy tính…")
        assertEquals(1, sent(s, "usage").size)
        s.store.apply(J("type" to "usage", "at" to now(), "limits" to JSONArray(listOf(J("name" to "5 giờ", "pct" to 42, "resets" to now() + 130 * 60_000 + 30_000), J("name" to "Tuần", "pct" to 91, "resets" to now() + 3 * 86_400_000L + 5000), J("name" to "Tuần (Fable)", "resets" to 0))), "note" to ""))
        s.has("đã dùng 42%", "còn 2 giờ 10 phút", "đã dùng 91%", "còn 3 ngày", "Tuần (Fable)", "chưa biết đã dùng", "Số lúc")
        assertEquals("Lượt dùng Claude: Tuần đã dùng 91%", chip().contentDescription)
        s.tap("Thôi")
        chip().performClick(); assertEquals(1, sent(s, "usage").size); s.tap("Thôi") // at most once in five minutes
        wait(s, 3 * 3_600_000L)
        chip().performClick(); assertEquals(2, sent(s, "usage").size)
        s.has("Đã tính lại từ đầu lúc", "Đang hỏi số mới")
        wait(s, 45_000); s.has("Máy tính chưa gửi số mới")
        // It could not find out: what was known stays, with the reason.
        s.store.apply(J("type" to "usage", "at" to now(), "limits" to JSONArray(), "note" to "Claude Code không trả lời"))
        s.has("đã dùng 91%", "Số cũ", "Claude Code không trả lời")
        Notifier(app).flush(); assertEquals(0, notes.activeNotifications.size)
    }

    @Test fun contextIsShownWhereTheSessionIs() {
        val s = day()
        s.store.apply(J("type" to "context", "sid" to "s1", "task" to 12, "used" to 126_000, "max" to 200_000, "model" to "claude-opus-5-6"))
        s.a.open("session:s1"); s.has("63% · 126k/200k · Opus 5.6"); s.lacks("sắp đầy")
        s.a.open("task:12"); s.has("63% · 126k/200k")
        s.a.open("session:s3"); s.lacks("Ngữ cảnh")
        s.store.apply(J("type" to "sessions", "folders" to JSONArray(), "items" to JSONArray(listOf(J("sid" to "s1", "name" to "Một", "cwd" to "D:\\a", "used" to 185_000, "max" to 200_000), J("sid" to "s3", "name" to "Hai", "cwd" to "D:\\a", "used" to 50_000, "model" to "claude-sonnet-4-5-20250929")))))
        s.has("Ngữ cảnh 50k token · Sonnet 4.5") // no percent without a size
        s.a.open("session:s1"); s.has("sắp đầy")
        s.a.open(null); s.tap("Claude"); s.has("ngữ cảnh 92%")
        listOf("claude-opus-4-5-20251101" to "Opus 4.5", "claude-opus-5-6[1m]" to "Opus 5.6", "lạ" to "lạ").forEach { (id, name) -> assertEquals("50% · 500k/1M · $name", Room(500_000, 1_000_000, id).words()) }
    }

    // ---- choices ----

    @Test fun aTapOnALongCardIsSeenAtOnceWhereTheFingerIs() {
        val s = day()
        change(s, 10, "rev" to 4, "body" to "TÓM TẮT\nTóm\n\nPLAN\n" + (1..50).joinToString("\n") { "$it. bước số $it của kế hoạch" } + "\n\nSẼ GỬI CHO $lan\nxong rồi em", "copy" to "xong rồi em")
        s.a.open("task:10"); wait(s, 1500)
        assertTrue(seen(s).any { "Đơn 48213" in it }) // from its first line
        repeat(8) { s.list.scrollBy(0, 3000) }
        s.store.apply(J("type" to "text", "task" to 10, "text" to "Máy báo thêm")) // does not pull the card away
        assertTrue("Duyệt, làm đi" in seen(s))
        click(view(s, "Duyệt, làm đi"))
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(17)) // one frame, before the store knows
        assertTrue(all(s.list).filterIsInstance<TextView>().any { "Đang chuyển lựa chọn" in it.text && it.getGlobalVisibleRect(Rect()) })
        assertTrue(seen(s).any { "chờ máy tính nhận" in it })
        net(true); Outbox.fail()
        assertTrue(seen(s).any { "Đã gửi lựa chọn" in it })
        change(s, 10, "rev" to 5, "status" to "fixing", "heading" to "⏳ Đang làm", "buttons" to buttons("close"))
        assertTrue(seen(s).any { "Đang làm…" in it })
    }

    @Test fun whatBecameOfAChoice() {
        val s = day()
        s.a.open("task:11"); wait(s, 1500)
        s.tap("Gửi qua Slack"); net(true); Outbox.fail()
        s.has("Đã gửi lựa chọn"); assertFalse("Gửi qua Slack" in s.texts())
        // Nobody answers for a minute.
        s.a.open(null); s.has("Đã gửi lựa chọn · Đỗ Minh")
        wait(s, 62_000); val end = System.nanoTime() + 5_000_000_000
        while (notes.activeNotifications.none { it.tag == "task:11" }) { assertTrue(System.nanoTime() < end); Thread.sleep(10) }
        s.has("Máy tính chưa trả lời · Đỗ Minh")
        s.a.open("task:11"); s.has("Máy tính chưa trả lời sau 1 phút", "Gửi qua Slack")
        // Then it types, and fails.
        change(s, 11, "rev" to 4, "status" to "fixing", "heading" to "📨 Đang gửi", "buttons" to buttons("close"))
        s.has("Đang gửi…"); s.lacks("Máy tính chưa trả lời")
        s.a.open(null); s.tap("Xem việc khác"); s.has("Đang gửi · Đỗ Minh")
        s.store.shown("task:11")
        receive(s, JSONObject(s.store.task(11)!!.json.toString()).put("rev", 5).put("status", "waiting").put("heading", "⚠️ Chưa gửi được").put("buttons", buttons("send", "close"))
            .put("body", s.store.task(11)!!.json.getString("body") + "\n\n⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC\nSlack chưa mở"))
        assertEquals(listOf("task:11" to "ask"), s.store.due())
        s.has("Chưa gửi được · Đỗ Minh")
        s.a.open("task:11"); s.has("Lần gửi trước chưa được", "Slack chưa mở", "Gửi qua Slack")
    }

    @Test fun offlineAndLimitAreSaid() {
        val s = day()
        s.a.open("task:11"); wait(s, 1500); s.tap("Gửi qua Slack"); net(false); Outbox.fail()
        s.has("Lựa chọn vừa rồi chưa làm được: không có mạng", "Gửi qua Slack")
        relay.code = 429; net(true); s.tap("Gửi qua Slack"); s.a.open(null); Outbox.fail()
        s.has("Lựa chọn chưa tới máy tính", "Hết lượt gửi miễn phí hôm nay")
        assertTrue(notes.activeNotifications.any { it.tag == "task:11" && it.notification.channelId == "ask" })
        // An outdated card: the computer says so and the choices are open again.
        relay.code = 200; s.a.open("task:11"); s.tap("Gửi qua Slack"); Outbox.fail(); wait(s, 1000)
        s.store.apply(J("type" to "text", "task" to 11, "text" to "Thẻ này đã cũ nên tôi CHƯA làm gì."))
        s.has("Thẻ này đã cũ", "Gửi qua Slack"); s.lacks("Đã gửi lựa chọn")
    }

    @Test fun oneChoiceIsSentOnceAndSurvivesTheScreen() {
        val s = day()
        s.a.open("task:11"); wait(s, 1500)
        view(s, "Gửi qua Slack").let { click(it); click(it) }
        assertEquals(1, sent(s, "action").size)
        s.run.recreate()
        val a = s.run.get()
        repeat(3) { shadowOf(a.loader.looper).idleFor(Duration.ofMillis(80)); shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(30)) }
        fun words() = all(a.window.decorView).filterIsInstance<TextView>().filter { it.isShown }.map { it.text.toString() }
        assertTrue(words().any { "Đã gửi lựa chọn" in it }); assertFalse("Gửi qua Slack" in words())
    }

    @Test fun aChoiceMadeInTheShadeIsKnownInTheApp() {
        val s = day(); net(true)
        Notifier(app).act("task:11", "Gửi qua Slack", J("id" to "q1", "type" to "action", "task" to 11, "rev" to 3, "action" to "send"))
        s.a.open("task:11"); s.has("Đã gửi lựa chọn"); 
        assertFalse("Gửi qua Slack" in s.texts())
    }

    @Test fun fileAndReasonBelowTheDraftAreShownWithTheDestination() {
        val body = "TÓM TẮT\nGửi bản mới\n\nSẼ GỬI CHO $lan\nBản mới đây em\n\nKÈM FILE\nD:\\out\\app.apk (3.1 MB)\n\n⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC\nmáy đang khoá"
        assertEquals(Triple(body.substringBefore("\n\nKÈM"), "D:\\out\\app.apk (3.1 MB)", "máy đang khoá"), Pages.tail(body, "Bản mới đây em"))
        assertEquals(Triple("a\nb\n\nKÈM FILE\nx", "", ""), Pages.tail("a\nb\n\nKÈM FILE\nx", "b\n\nKÈM FILE\nx")) // the owner's own words
        val s = day()
        change(s, 10, "rev" to 4, "kind" to "reply", "heading" to "⚠️ Chưa gửi được", "body" to body, "copy" to "Bản mới đây em", "buttons" to buttons("send", "close"))
        for (box in listOf("task:10", "chat:$lan")) { s.a.open(box); s.has("Sẽ gửi cho $lan", "Bản mới đây em", "Gửi kèm file", "app.apk (3.1 MB)", "Lần gửi trước chưa được", "máy đang khoá", "Gửi qua Slack") }
        s.a.open(null); s.settle()
        receive(s, JSONObject(s.store.task(10)!!.json.toString()).put("rev", 5)); Notifier(app).flush()
        val n = notes.activeNotifications.single { it.tag == "task:10" }.notification
        val long = n.extras.getCharSequence("android.bigText").toString()
        if (n.actions.any { it.title == "Gửi qua Slack" }) assertTrue(long, "app.apk" in long && "SẼ GỬI CHO $lan" in long)
        else assertTrue(n.actions.any { it.title == "Mở app để xem" })
    }

    @Test fun newWordsForTheSameQuestionDoNotRing() {
        val s = day()
        fun card(rev: Int, again: Boolean) = JSONObject(s.store.task(11)!!.json.toString()).put("rev", rev).put("title", "Lời $rev").apply { if (again) put("again", true) }
        receive(s, card(4, true)); Notifier(app).flush()
        assertEquals("Lời 4", s.store.task(11)!!.json.getString("title"))
        assertEquals(0, notes.activeNotifications.size)
        receive(s, card(5, false)); Notifier(app).flush(); assertEquals(1, notes.activeNotifications.size)
        receive(s, card(6, true)); Notifier(app).flush()
        // Drawn anew, so its buttons are those of the card as it now is.
        val i = shadowOf(notes.activeNotifications.single().notification.actions.last { it.title in listOf("Gửi qua Slack", "Kết thúc việc") }.actionIntent).savedIntent
        assertEquals(6, JSONObject(i.getStringExtra("json")!!).getInt("rev"))
    }

    @Test fun anEditedAnswerGoesAgainWithTheCardAsItIs() {
        val s = day()
        s.a.open("task:11"); wait(s, 1500); s.tap("Sửa câu này rồi gửi"); s.type("Câu của tôi"); s.tap("Gửi")
        val j = sent(s, "send").single()
        s.store.apply(J("type" to "fail", "cid" to j.getString("id"), "chat" to "#kho-van", "task" to 11, "error" to "Slack chưa mở"))
        change(s, 11, "rev" to 5); wait(s, 1500)
        s.tap("Gửi lại"); assertEquals(listOf(3, 5), sent(s, "send").map { it.getInt("rev") })
        s.store.apply(J("type" to "fail", "cid" to sent(s, "send").last().getString("id"), "chat" to "#kho-van", "task" to 11, "error" to "Slack chưa mở"))
        change(s, 11, "rev" to 6, "chat" to person); s.has("Câu của tôi"); s.lacks("Gửi lại")
    }

    // ---- waiting for the computer ----

    @Test fun wordsNobodyAnswersAreNotCalledDelivered() {
        for (box in listOf("assistant", "session:s3")) {
            fresh(); val s = day()
            s.a.open(box); s.type("Gửi báo cáo cho sếp"); s.tap("Gửi")
            s.has("Đang gửi…")
            net(true); Outbox.fail(); s.lacks("Đang gửi…")
            wait(s, 6 * 60_000L); wait(s, 11_000); assertTrue(sent(s, "ping").isNotEmpty())
            wait(s, 30_000); s.has("Máy tính không trả lời từ", "Quá 10 phút", "Máy tính chưa trả lời")
            receive(s, J("type" to "status", "text" to "x")) // any word from it is a sign of life
            s.lacks("Máy tính không trả lời")
        }
    }

    @Test fun whatNeverLeftIsNotLostWithTheApp() {
        val s = day(); s.a.open("assistant"); s.type("Việc quan trọng"); s.tap("Gửi"); s.settle()
        val id = s.store.messages("assistant").last().cid
        s.run.pause().stop().destroy(); s.store.close(); fresh()
        val t = Screen("assistant")
        t.has("Việc quan trọng", "Chưa gửi được, app bị tắt trước khi gửi xong")
        t.tap("Gửi lại"); assertEquals(listOf(id), sent(t, "text").map { it.getString("id") })
    }

    @Test fun aSwitchWaitsAsLongAsItsCommandLives() {
        val s = day(); s.tap("Tự sửa code: tắt"); s.tap("Bật"); net(true); Outbox.fail(); s.has("đang bật…")
        wait(s, 61_000); s.has("Tự sửa code: chờ máy tính…")
        wait(s, 600_000); s.has("Tự sửa code: tắt", "Máy tính không trả lời lệnh bật tắt lúc")
        s.store.apply(J("type" to "settings", "autopilot" to true, "auto_all" to true)); s.has("Tự sửa code: bật"); s.lacks("lệnh bật tắt")
    }

    @Test fun reloadingSaysThatItWorks() {
        val s = day(); net(true); s.type("/tải lại"); s.tap("Gửi"); s.has("Đang tải lại từ máy tính…"); Outbox.fail(); wait(s, 1000)
        receive(s, J("type" to "batch", "old" to true, "items" to JSONArray())); s.has("Đã tải lại lúc")
        wait(s, 30_000); s.lacks("Đã tải lại lúc")
    }

    @Test fun messagesOfALongGapAreNews() {
        val s = day(); s.a.open(null)
        app.getSharedPreferences("link", 0).edit().putLong("linked", now() - 13 * 3_600_000L).commit(); assertTrue(s.store.linked())
        fun msg(mid: Int, chat: String, ago: Long) = J("type" to "msg", "mid" to mid, "chat" to chat, "how" to "in", "text" to "Gấp $mid", "at" to now() - ago * 3_600_000, "direct" to true)
        val batch = J("type" to "batch", "old" to true, "items" to JSONArray((0..6).map { msg(7000 + it, "Người Mới $it", 1) } + msg(7100, "Người Mới 0", 2) + msg(7200, "Người Cũ", 20)))
        receive(s, batch)
        assertEquals(listOf(2, 1, 1, 0), listOf("Người Mới 0", "Người Mới 1", "Người Mới 6", "Người Cũ").map { s.store.chats(it).single().unread })
        assertEquals(5, s.store.due().count { it.first.startsWith("chat:") })
        receive(s, J("type" to "batch", "old" to true, "items" to JSONArray(listOf(msg(7300, "Người Mới 1", 1)))))
        assertEquals(1, s.store.chats("Người Mới 1").single().unread) // an ordinary reload is not news
    }

    // ---- sessions ----

    @Test fun aSessionThatDidNotStartStaysAndAnAnswerIsMarked() {
        val s = day(); s.tap("Claude"); s.tap("Phiên mới"); s.tap("deskdive")
        dialog().filterIsInstance<EditText>().first().setText("Câu dài công phu"); s.tap("Chạy"); net(false); Outbox.fail(); s.settle()
        val list = J("type" to "sessions", "folders" to JSONArray(), "items" to JSONArray(listOf(J("sid" to "s2", "name" to "Dọn", "cwd" to "D:\\a", "live" to true))))
        s.store.apply(list); s.a.open(null); s.has("Câu dài công phu", "Dọn"); s.lacks("Viết ghi chú")
        s.store.apply(J("type" to "session_msg", "sid" to "s2", "how" to "claude", "text" to "Có 3 lỗi")); s.has("Claude · 1")
        s.a.open("session:s2"); s.has("Có 3 lỗi"); s.settle(); assertEquals(0, s.store.session("s2")!!.unread)
        s.store.apply(list); s.a.open(null); s.lacks("Claude · 1")
    }

    @Test fun stoppingASessionIsShown() {
        val s = day(); s.a.open("session:s1"); s.tap("Dừng"); s.has("Đang dừng…"); assertFalse("Dừng" in s.texts())
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        s.store.apply(J("type" to "session_msg", "sid" to "s1", "how" to "note", "text" to "Không dừng được")); s.has("Đang làm…", "Dừng")
    }

    // ---- places and drafts ----

    @Test fun theReadingPlaceIsKept() {
        val s = day(); repeat(200) { s.store.put("session:s3", "claude", "dòng $it", 10_000L + it) }
        s.a.open("session:s3"); s.settle(); s.list.scrollBy(0, -3000)
        val at = seen(s).first { "dòng" in it }
        s.a.open(null); s.settle(); s.a.open("session:s3"); assertEquals(at, seen(s).first { "dòng" in it })
        s.run.recreate()
        val a = s.run.get(); repeat(3) { shadowOf(a.loader.looper).idleFor(Duration.ofMillis(80)); shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(30)) }
        assertEquals(at, all(a.findViewById(R.id.list)).filterIsInstance<TextView>().first { "dòng" in it.text && it.getGlobalVisibleRect(Rect()) }.text.toString())
    }

    @Test fun unfoldingStaysAndALongAnswerStartsAtItsBeginning() {
        val s = day()
        s.store.apply(J("type" to "events", "sid" to "s1", "task" to 0, "items" to JSONArray((1..60).map { J("how" to "tool", "text" to "Bash\tlệnh $it") })))
        s.a.open("session:s1"); s.settle(); click(view(s, "xem hết"))
        assertTrue(seen(s).toString(), seen(s).any { "thu gọn" in it })
        s.a.open("session:s3"); s.settle()
        s.store.apply(J("type" to "session_msg", "sid" to "s3", "how" to "claude", "text" to (1..60).joinToString("\n\n") { "Đoạn $it của câu trả lời rất dài, có nhiều chữ để đọc." }))
        assertTrue(seen(s).toString(), seen(s).any { it.startsWith("Đoạn 1 ") })
        s.store.apply(J("type" to "session_msg", "sid" to "s3", "how" to "claude", "text" to "ngắn")); s.settle()
        assertTrue(seen(s).any { it.startsWith("Đoạn 1 ") }) // still being read
    }

    @Test fun aThreadLeadsToItsWork() {
        val s = day(); s.a.open("thread:C1:1.5"); s.has("Việc của thread này")
        s.tap("Hỏi bản 2.14 có chạy với máy quét cũ không"); assertEquals("task:11", MainActivity.showing)
    }

    @Test fun typedWordsOutliveTheApp() {
        val s = day(); s.a.open("chat:$lan"); s.type("một tin dài"); s.a.open("assistant"); s.tap("Trạng thái")
        dialog().filterIsInstance<EditText>().first().setText("đi khám tới 5h"); ShadowDialog.getLatestDialog().cancel(); s.settle()
        s.a.open("task:11"); s.settle(); wait(s, 1500); s.tap("Sửa câu này rồi gửi"); s.type("câu đang sửa")
        s.run.pause().stop().destroy()
        val t = Screen("chat:$lan"); assertEquals("một tin dài", t.input.text.toString())
        t.a.open("task:11"); t.has("Câu bạn sửa"); assertEquals("câu đang sửa", t.input.text.toString())
        t.a.open("assistant"); t.tap("Trạng thái"); assertEquals("đi khám tới 5h", dialog().filterIsInstance<EditText>().first().text.toString())
    }
}
