package vn.deskdive.phone

import android.content.Intent
import android.view.View
import android.widget.TextView
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog

/** Draws every main screen to build/shots, and checks what a picture cannot show. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ShotsTest {
    private fun shots(name: String, qualifiers: String, scale: Float = 1f) {
        RuntimeEnvironment.setQualifiers(qualifiers)
        RuntimeEnvironment.setFontScale(scale)
        fresh()
        val s = Screen()
        s.shot("$name-0-ghep")
        Day.fill(s.store)
        s.shot("$name-1-viec"); check(s)
        s.tap("Slack")
        s.shot("$name-2-slack"); check(s)
        s.tap("Claude")
        s.shot("$name-3-claude"); check(s)
        listOf("task:10" to "duyet", "task:11" to "tra-loi", "task:12" to "dang-lam", "session:s1" to "phien", "chat:Nguyễn Thị Ngân Hà" to "chat", "chat:#kho-van" to "kenh", "assistant" to "tro-ly")
            .forEachIndexed { i, (box, file) ->
                s.a.runOnUiThread { s.a.open(box) }
                s.shot("$name-${i + 4}-$file"); check(s)
            }
        s.a.runOnUiThread { s.a.open("chat:#kho-van", 0) }
        s.shot("$name-9b-thread"); check(s)
        listOf("Minh Do: Máy quét TC15 ở Củ Chi có cần cập nhật gì không anh?" to "in", "Có em, cập nhật app quét lên 3.2 trước rồi dùng bình thường." to "auto").forEachIndexed { i, (text, how) ->
            s.store.apply(J("type" to "msg", "mid" to 800 + i, "chat" to "#kho-van", "how" to how, "text" to text, "at" to System.currentTimeMillis() + i, "direct" to false, "thread" to "C1:1.5"))
        }
        s.a.runOnUiThread { s.a.open("thread:C1:1.5") }
        s.shot("$name-9c-mot-thread"); check(s)
        s.a.open("task:11")
        s.tap("Sửa câu này rồi gửi")
        s.shot("$name-5b-sua"); check(s)
        s.a.open(null)
        s.tap("Việc")
        s.type("/")
        s.shot("$name-b-lenh"); check(s)
        s.type("")
        s.tap("Tự sửa code: tắt")
        val d = ShadowDialog.getLatestDialog()
        s.shot("$name-c-hoi", d.window!!.decorView)
        d.dismiss()
        s.tap("Claude"); s.tap("Phiên mới"); s.tap("deskdive")
        s.shot("$name-d-phien-moi", ShadowDialog.getLatestDialog().window!!.decorView)
        ShadowDialog.getLatestDialog().dismiss()
    }

    /** Anything that can be tapped is at least 48dp in both directions and has words for a screen reader. */
    private fun check(s: Screen) {
        val min = s.a.dp(48) - 1
        // The name of the page keeps its place beside the buttons.
        assertTrue("no room for the title", all(s.a.window.decorView).filterIsInstance<TextView>().first { it.isShown }.width >= s.a.dp(60))
        all(s.a.window.decorView).filter { it.hasOnClickListeners() && it.isShown && it.width > 0 }.forEach { v ->
            val says = all(v).joinToString(" ") { (it as? TextView)?.text?.toString().orEmpty() + (it.contentDescription ?: "") }.trim()
            assertTrue("$says is ${v.width}x${v.height}, needs $min", v.height >= min && v.width >= min)
            assertTrue("$v says nothing", says.isNotEmpty())
        }
    }

    @Test fun states() {
        RuntimeEnvironment.setQualifiers("w411dp-h891dp-night-420dpi")
        fresh()
        Screen().store.pair(CODE)
        fresh()
        val s = Screen()
        s.shot("tt-1-mat-mang")
        s.store.online = true
        s.shot("tt-2-lan-dau")
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 0, "left" to 12))
        s.shot("tt-3-trong")
        s.has("Chưa có việc nào", "chỉ còn 12 lượt")
        Day.fill(s.store)
        s.a.open("chat:Lê Văn Trọng")
        s.type("Được em, gửi trước 10h nhé")
        s.tap("Gửi")
        Outbox.fail()
        s.shot("tt-4-chua-gui")
        s.a.open(null)
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 1, "left" to 90, "locked" to true))
        s.shot("tt-5-may-khoa")
        s.tap("DeskDive")
        s.shot("tt-6-may-khoa-chi-tiet", ShadowDialog.getLatestDialog().window!!.decorView)
        ShadowDialog.getLatestDialog().dismiss()
        FakeRelay().use { relay ->
            relay.code = 429
            s.a.getSharedPreferences("link", 0).edit().putString("relay", relay.url).commit()
            s.a.open("chat:Phạm Hoàng Nguyên Khánh Linh (Phòng Vận hành kho miền Nam)")
            s.type("Mai anh xem")
            s.tap("Gửi")
            Outbox.fail()
            s.has("Hết lượt gửi miễn phí hôm nay. Tin gửi từ đây chưa tới được máy tính.", "Chưa gửi được, hết lượt", "Gửi lại")
            s.shot("tt-7-het-luot")
            s.a.open(null)
            s.shot("tt-8-het-luot-viec")
            // No network says nothing about the quota; a message that gets through ends it.
            s.a.getSharedPreferences("link", 0).edit().putString("relay", "https://relay.invalid").commit()
            s.type("alo"); s.tap("Gửi"); Outbox.fail()
            s.has("Hết lượt gửi miễn phí hôm nay")
            s.a.getSharedPreferences("link", 0).edit().putString("relay", relay.url).commit()
            relay.code = 200
            s.type("alo"); s.tap("Gửi"); Outbox.fail()
            s.lacks("Hết lượt gửi miễn phí hôm nay. Tin")
        }
    }

    /** What the owner sees while something waits, changes, is taken back, or cannot be told. */
    private fun waits(name: String, night: String) {
        RuntimeEnvironment.setQualifiers("w411dp-h891dp-$night-420dpi")
        fresh()
        val s = Screen()
        Day.fill(s.store)
        s.a.open("chat:Lê Văn Trọng")
        s.type("Được em, gửi trước 10h nhé"); s.tap("Gửi")
        s.store.apply(J("type" to "pong", "version" to "0.3.0", "running" to 1, "left" to 90, "locked" to true))
        s.shot("$name-cho-1"); check(s)
        s.a.open("task:11"); s.settle()
        s.store.apply(org.json.JSONObject(s.store.task(11)!!.json.toString()).put("rev", 4))
        s.shot("$name-cho-2-vua-doi")
        org.robolectric.Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(android.app.NotificationManager::class.java)).setNotificationsEnabled(false)
        s.run.pause().resume()
        s.a.open(null); s.has("Thông báo đang tắt")
        s.shot("$name-cho-3-tat-bao"); check(s)
    }
    @Test fun waitsDark() = waits("toi", "night")
    @Test fun waitsLight() = waits("sang", "notnight")

    /** Links, usage, context and what becomes of a choice. */
    private fun version031(name: String, night: String, size: String = "w411dp-h891dp", scale: Float = 1f) {
        RuntimeEnvironment.setQualifiers("$size-$night-420dpi")
        RuntimeEnvironment.setFontScale(scale)
        fresh()
        val s = Screen()
        Day.fill(s.store)
        val now = System.currentTimeMillis()
        val pr = "bitbucket.org/congtyabc/swa/pull-requests/4379"
        s.store.apply(J("type" to "pong", "version" to "0.3.1", "running" to 1, "left" to 99))
        s.store.apply(J("type" to "usage", "at" to now, "limits" to org.json.JSONArray(listOf(J("name" to "5 giờ", "pct" to 42, "resets" to now + 7_800_000), J("name" to "Tuần", "pct" to 76, "resets" to now + 300_000_000), J("name" to "Tuần (Fable)", "pct" to 93, "resets" to now + 300_000_000))), "note" to ""))
        s.store.apply(J("type" to "context", "sid" to "s1", "task" to 12, "used" to 126_000, "max" to 200_000, "model" to "claude-opus-5-6"))
        s.store.apply(J("type" to "context", "sid" to "s3", "used" to 185_000, "max" to 200_000, "model" to "claude-opus-5-6"))
        s.store.apply(J("type" to "msg", "mid" to 900, "chat" to "Lê Văn Trọng", "how" to "in", "text" to "Anh duyệt $pr giúp em, file Store.kt sửa rồi", "at" to now, "direct" to true))
        s.store.apply(J("type" to "msg", "mid" to 901, "chat" to "Lê Văn Trọng", "how" to "me", "text" to "Ok, em xem thêm congtyabc.atlassian.net/jira/browse/X-1", "at" to now + 1, "direct" to true))
        s.a.open("chat:Lê Văn Trọng"); s.shot("$name-31-link"); check(s)
        s.tap("Lượt dùng Claude: Tuần đã dùng 76%"); s.shot("$name-31-luot-dung", ShadowDialog.getLatestDialog().window!!.decorView); s.tap("Thôi")
        s.a.open("session:s1"); s.shot("$name-31-ngu-canh"); check(s)
        s.a.open(null); s.tap("Claude"); s.shot("$name-31-phien"); check(s)
        s.a.open("task:11"); s.tap("Gửi qua Slack"); s.shot("$name-31-vua-bam"); check(s)
        val card = org.json.JSONObject(s.store.task(11)!!.json.toString())
        s.store.apply(org.json.JSONObject("$card").put("rev", 4).put("status", "fixing").put("heading", "📨 Đang gửi")); s.shot("$name-31-dang-gui"); check(s)
        s.a.open(null); s.tap("Việc"); s.shot("$name-31-viec-dang-gui"); s.a.open("task:11")
        s.store.apply(org.json.JSONObject("$card").put("rev", 5).put("heading", "⚠️ Chưa gửi được").put("body", card.getString("body") + "\n\nKÈM FILE\nD:\\out\\app.apk (3.1 MB)\n\n⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC\nSlack chưa mở trên máy tính"))
        s.shot("$name-31-gui-loi"); check(s)
        s.a.open(null); s.tap("Việc"); s.shot("$name-31-viec"); check(s)
    }
    @Test fun version031Dark() = version031("toi", "night")
    @Test fun version031Light() = version031("sang", "notnight")
    @Test fun version031Small() = version031("nho", "notnight", "w360dp-h640dp", 1.3f)

    @Test fun dark() = shots("toi", "w411dp-h891dp-night-420dpi")
    @Test fun light() = shots("sang", "w411dp-h891dp-notnight-420dpi")
    @Test fun small() = shots("nho", "w360dp-h640dp-night-xhdpi")
    @Test fun bigText() = shots("chu-to", "w360dp-h640dp-notnight-xhdpi", 1.3f)

    @Test @Config(qualifiers = "notnight") fun lightColoursAreReadable() = contrast()
    @Test @Config(qualifiers = "night") fun darkColoursAreReadable() = contrast()

    private fun contrast() {
        val c = RuntimeEnvironment.getApplication()
        fun lum(id: Int) = android.graphics.Color.luminance(c.getColor(id))
        fun ratio(a: Int, b: Int) = (maxOf(lum(a), lum(b)) + .05) / (minOf(lum(a), lum(b)) + .05)
        for (t in listOf(R.color.ink, R.color.soft, R.color.accent, R.color.good, R.color.alert)) for (b in listOf(R.color.bg, R.color.card, R.color.code))
            assertTrue("${c.resources.getResourceEntryName(t)} on ${c.resources.getResourceEntryName(b)}: ${ratio(t, b)}", ratio(t, b) >= 4.5)
        assertTrue(ratio(R.color.on_accent, R.color.accent) >= 4.5)
    }
}
