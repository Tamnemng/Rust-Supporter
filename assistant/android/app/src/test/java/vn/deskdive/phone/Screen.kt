package vn.deskdive.phone

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.robolectric.Robolectric
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowDialog
import java.io.File
import java.time.Duration

internal fun J(vararg p: Pair<String, Any>) = JSONObject().apply { p.forEach { put(it.first, it.second) } }
internal fun all(v: View): List<View> = listOf(v) + if (v is ViewGroup) (0 until v.childCount).flatMap { all(v.getChildAt(it)) } else listOf()
internal val CODE = "deskdive1|" + java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32) { 7 }) + "|https://relay.invalid"

/** The store lives as long as the process, which here is longer than one test. */
internal fun fresh() { MainActivity.net = Outbox; Outbox.clear(); MainActivity.logged.clear(); Store::class.java.getDeclaredField("one").apply { isAccessible = true }.set(null, null) }

/** What would go to the relay waits here until a test lets it try. There is no network, so it then fails. */
internal object Outbox : java.util.concurrent.Executor {
    private val waiting = ArrayDeque<Runnable>()
    override fun execute(r: Runnable) { synchronized(waiting) { waiting.addLast(r) } }
    fun clear() = synchronized(waiting) { waiting.clear() }
    fun fail() { while (true) (synchronized(waiting) { waiting.removeFirstOrNull() } ?: return).run() }
}

/** The real screen, driven the way a finger would. */
internal class Screen(box: String? = null) {
    val run = Robolectric.buildActivity(MainActivity::class.java, Intent().apply { box?.let { putExtra("box", it) } }).setup()
    val a: MainActivity get() = run.get()
    val store = Store.get(RuntimeEnvironment.getApplication())
    val list: RecyclerView get() = a.findViewById(R.id.list)
    val input: EditText get() = a.findViewById(R.id.input)

    init { settle() }

    /** Lets the loader build a page and the screen show it. */
    fun settle() = repeat(3) {
        shadowOf(a.loader.looper).idleFor(Duration.ofMillis(60))
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(20))
    }

    /** The question on top, also when another one that lay over it is gone. */
    fun top() = ShadowDialog.getShownDialogs().lastOrNull { it.isShowing }
    private fun roots() = listOfNotNull(top()?.window?.decorView, a.window.decorView)
    private fun shown(v: View): Boolean = v.visibility == View.VISIBLE && (v.parent as? View)?.let(::shown) != false
    fun texts() = roots().flatMap(::all).filterIsInstance<TextView>().filter(::shown).map { it.text.toString() }

    fun has(vararg w: String) {
        settle()
        val now = texts()
        w.forEach { assertTrue("$it not in $now", now.any { t -> it in t }) }
    }
    fun lacks(w: String) { settle(); assertTrue("$w in ${texts()}", texts().none { w in it }) }

    private fun find(label: String): View {
        settle()
        val seen = roots().flatMap(::all).filter(::shown)
        var v: View? = seen.firstOrNull { it is TextView && it.text.toString() == label || it.contentDescription == label }
            ?: seen.firstOrNull { it is TextView && it.text.toString().substringBefore(" · ") == label } // a tab with its count
        while (v != null && !v.hasOnClickListeners()) v = v.parent as? View
        return v ?: throw AssertionError("nothing to tap for $label in ${texts()}")
    }
    fun tap(label: String) { find(label).performClick(); settle() }
    fun hold(label: String) { find(label).performLongClick(); settle() }
    fun type(s: String) { input.setText(s); settle() }

    fun shot(name: String, of: View = a.window.decorView) {
        settle()
        val b = Bitmap.createBitmap(of.width, of.height, Bitmap.Config.ARGB_8888)
        of.draw(Canvas(b))
        File("build/shots").apply { mkdirs() }.resolve("$name.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
        b.recycle()
    }
}

/** A working day of someone who is away from the computer. */
internal object Day {
    private fun buttons(vararg b: Pair<String, String>) = JSONArray(b.map { JSONArray(listOf(it.first, it.second)) })
    private val PLAN = "1. Trong StockService.reserve(), khoá dòng tồn kho trước khi trừ (SELECT … FOR UPDATE).\n2. Bỏ đoạn đọc cache khi đang giữ hàng, vì cache trễ 30 giây.\n3. Thêm test cho hai đơn đặt cùng lúc món cuối cùng.\n\nChỉ sửa trên nhánh fix/stock-race, chưa đẩy lên server."

    fun fill(s: Store) {
        val now = System.currentTimeMillis()
        s.pair(CODE)
        s.needsSync()
        s.online = true
        s.apply(J("type" to "pong", "version" to "0.3.0", "running" to 2, "left" to 183))
        s.apply(J("type" to "settings", "autopilot" to false, "auto_all" to true))
        s.apply(J("type" to "status", "text" to "đang họp tới 4h (lúc 14:02)"))
        val lan = "Nguyễn Thị Ngân Hà"
        listOf(lan to true, "Lê Văn Trọng" to true, "Phạm Hoàng Nguyên Khánh Linh (Phòng Vận hành kho miền Nam)" to true, "#kho-van" to false, "#release" to false)
            .forEach { (n, d) -> s.apply(J("type" to "chat", "chat" to n, "auto" to (n == lan), "direct" to d)) }
        var mid = 1
        fun msg(chat: String, how: String, text: String, ago: Int) = s.apply(J("type" to "msg", "mid" to mid++, "chat" to chat, "how" to how, "text" to text, "at" to now - ago * 60_000L))
        msg(lan, "in", "Anh ơi, đơn 48213 bị trừ kho hai lần, anh xem giúp em với ạ", 55)
        msg(lan, "auto", "Dạ anh đang họp, trợ lý của anh xem log trước nhé. Khoảng 15 phút có kết quả.", 54)
        msg(lan, "in", "Dạ vâng. Em gửi thêm link: https://admin.kho.vn/orders/48213", 50)
        msg(lan, "me", "Ok em, 4h anh gọi lại", 21)
        msg("Lê Văn Trọng", "in", "Mai em gửi báo cáo tuần được không?", 12)
        msg("Phạm Hoàng Nguyên Khánh Linh (Phòng Vận hành kho miền Nam)", "in", "Số liệu tồn kho tháng 12 của kho Bình Dương vẫn lệch 214 thùng so với kiểm kê thực tế, anh kiểm tra lại giúp em", 90)
        msg("#kho-van", "in", "@Tâm bản 2.14 có chạy được với máy quét cũ không?", 8)
        msg("#release", "in", "2.14 lên production lúc 18h", 200)
        listOf(Triple("C1:1.5", "@Tâm bản 2.14 có chạy được với máy quét cũ không?", true), Triple("C1:1.7", "Lỗi in tem ở kho Củ Chi, ai rảnh xem với", false),
            Triple("C1:1.9", "Đề xuất đổi luồng nhập hàng: quét pallet trước, quét thùng sau, bỏ bước xác nhận thủ công ở cửa kho", false))
            .forEachIndexed { i, t -> s.apply(J("type" to "thread", "key" to t.first, "chat" to "#kho-van", "title" to t.second, "auto" to t.third, "at" to now - i * 3_600_000L)) }
        fun card(id: Int, vararg p: Pair<String, Any>) = s.apply(J("type" to "card", "task" to id, "rev" to 3, "copy" to "", "chat" to "", "mine" to false, "channel" to "", "thread" to "", "quiet" to false, *p))
        card(9, "heading" to "✅ Đã sửa", "from" to "Lê Văn Đức", "title" to "Nút Lưu không ăn trên iPad", "body" to "TÓM TẮT\nĐã sửa.", "status" to "closed", "kind" to "fix", "mine" to true, "buttons" to JSONArray())
        card(10, "heading" to "🐛 Cần duyệt plan", "from" to lan, "title" to "Đơn 48213 bị trừ kho hai lần", "status" to "waiting", "kind" to "fix", "channel" to lan, "chat" to lan,
            "body" to "TÓM TẮT\nHai yêu cầu giữ hàng chạy cùng lúc và cùng đọc số tồn cũ, nên đơn 48213 bị trừ hai lần.\n\nREPO\nkho-be\n\nPLAN\n$PLAN\n\nSẼ GỬI CHO $lan\nĐã tìm ra lỗi rồi em, anh đang sửa, tối nay lên bản vá nhé.",
            "copy" to "Đã tìm ra lỗi rồi em, anh đang sửa, tối nay lên bản vá nhé.", "buttons" to buttons("approve" to "Duyệt, làm đi", "send" to "Gửi qua Slack", "close" to "Kết thúc việc"))
        card(11, "heading" to "💬 Gợi ý trả lời", "from" to "Đỗ Minh", "title" to "Hỏi bản 2.14 có chạy với máy quét cũ không", "status" to "waiting", "kind" to "reply", "channel" to "#kho-van", "chat" to "#kho-van", "thread" to "C1:1.5",
            "body" to "TÓM TẮT\nMinh cần biết trước 18h để báo kho.\n\nSẼ GỬI VÀO THREAD Ở #kho-van\nDưới tin \"@Tâm bản 2.14 có chạy được với máy quét cũ không?\"\nChạy được em nhé. Máy quét Zebra TC20 trở lên không phải làm gì thêm, TC15 thì cập nhật app quét lên 3.2 trước.",
            "copy" to "Chạy được em nhé. Máy quét Zebra TC20 trở lên không phải làm gì thêm, TC15 thì cập nhật app quét lên 3.2 trước.", "buttons" to buttons("send" to "Gửi qua Slack", "close" to "Kết thúc việc"))
        card(12, "heading" to "⏳ Đang làm", "from" to "bạn", "title" to "Xem lỗi tồn kho lệch ở kho-fe", "status" to "fixing", "kind" to "fix", "mine" to true, "channel" to "phone",
            "body" to "TÓM TẮT\nTrang tồn kho cộng cả hàng đang giữ.\n\nREPO\nkho-fe", "buttons" to buttons("close" to "Dừng và kết thúc việc"))
        s.put("task:12", "me", "❯ Duyệt, làm đi")
        s.apply(J("type" to "events", "sid" to "", "task" to 12, "items" to JSONArray(listOf(
            J("how" to "tool", "text" to "Grep\tavailableQty|reservedQty"), J("how" to "tool", "text" to "Read\tsrc/pages/stock/StockTable.tsx"),
            J("how" to "claude", "text" to "Tìm ra chỗ sai: `StockTable` cộng `reservedQty` vào tồn khả dụng. Tôi sửa rồi chạy test."),
            J("how" to "tool", "text" to "Edit\tsrc/pages/stock/StockTable.tsx"), J("how" to "tool", "text" to "Edit\tsrc/pages/stock/useStock.ts"),
            J("how" to "tool", "text" to "Read\tsrc/pages/stock/StockTable.test.tsx"), J("how" to "tool", "text" to "Edit\tsrc/pages/stock/StockTable.test.tsx"),
            J("how" to "tool", "text" to "Bash\tpnpm vitest run src/pages/stock --reporter=verbose --coverage.enabled=false")))))
        s.apply(J("type" to "sessions", "folders" to JSONArray(listOf("kho-be", "kho-fe", "deskdive")), "items" to JSONArray(listOf(
            J("sid" to "s1", "name" to "Gộp API báo cáo tồn kho", "cwd" to "D:\\work\\kho-be", "live" to true, "forked" to true, "busy" to true),
            J("sid" to "s2", "name" to "Dọn cấu hình CI", "cwd" to "D:\\work\\kho-fe", "live" to true, "forked" to false, "busy" to false),
            J("sid" to "s3", "name" to "Viết ghi chú phát hành 2.14", "cwd" to "D:\\work\\kho-be", "live" to false, "forked" to false, "busy" to false)))))
        s.put("session:s1", "me", "Gộp hai API báo cáo tồn kho lại, giữ nguyên đường dẫn cũ", now - 134_000)
        s.apply(J("type" to "events", "sid" to "s1", "task" to 0, "items" to JSONArray(listOf(
            J("how" to "tool", "text" to "Read\tsrc/report/stock.rs"),
            J("how" to "claude", "text" to "## Hai API khác nhau ở đâu\n\nCả hai đọc cùng bảng, chỉ khác **cách làm tròn** và `warehouse_id`:\n\n| API | Làm tròn | Kho |\n|---|---|---|\n| /v1/stock | 2 số | bắt buộc |\n| /v2/stock | không | tuỳ chọn |\n\nTôi sẽ:\n\n- giữ `/v2/stock` làm bản chính\n- cho `/v1/stock` gọi lại nó, làm tròn ở lớp ngoài\n\n```rust\npub async fn stock_v1(q: Query<StockQuery>) -> Result<Json<Vec<Row>>> {\n    let rows = stock_v2(q).await?;\n    Ok(Json(rows.into_iter().map(round2).collect()))\n}\n```\n\nTài liệu: https://docs.rs/axum"),
            J("how" to "tool", "text" to "Bash\tcargo test report")))))
        s.put("assistant", "me", "tóm tắt", now - 3_000_000)
        s.apply(J("type" to "text", "text" to "Hôm nay có **3 việc** mới:\n\n- Đơn 48213 trừ kho hai lần: chờ bạn duyệt\n- Hỏi máy quét cũ: có câu trả lời sẵn\n- Tồn kho lệch ở kho-fe: đang sửa"))
    }
}
