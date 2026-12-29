package vn.deskdive.phone

import android.graphics.Rect
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.time.Duration

/** One tap on "Duyệt" is enough. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w400dp-h900dp-xhdpi")
class TapTest {
    @Before fun clean() = fresh()

    private fun day() = Screen().also { Day.fill(it.store); it.a.open("task:10"); it.settle() }
    private fun card(s: Screen, vararg p: Pair<String, Any>) = s.store.apply(JSONObject(s.store.task(10)!!.json.toString()).apply { p.forEach { put(it.first, it.second) } })
    private fun sent(s: Screen) = s.store.messages("task:10").count { it.wire.isNotEmpty() && JSONObject(it.wire).optString("action") == "approve" }
    private fun button(s: Screen): View {
        var v: View? = all(s.list).first { it is TextView && it.text.toString() == "Duyệt, làm đi" }
        while (!v!!.hasOnClickListeners()) v = v.parent as View
        return v
    }

    @Test fun aNewNumberForTheSameWordsDoesNotSwallowTheTap() {
        val s = day()
        card(s, "rev" to 4)
        s.tap("Duyệt, làm đi")
        assertEquals(1, sent(s))
    }

    /** As the computer now answers an approval: the card first, then the words. */
    @Test fun theButtonDoesNotComeBackAfterAnApproval() {
        val s = day()
        s.tap("Duyệt, làm đi")
        card(s, "rev" to 4, "status" to "fixing", "heading" to "⏳ Đang làm", "buttons" to JSONArray("[[\"close\",\"Dừng và kết thúc việc\"]]"))
        s.store.apply(J("type" to "text", "task" to 10, "text" to "🔧 Bắt đầu sửa trên nhánh riêng. Xong tôi báo."))
        s.settle(); assertFalse("Duyệt, làm đi" in s.texts())
        assertNull(s.store.tap(s.store.task(10)!!))
        s.a.open(null); s.tap("Xem việc khác"); s.has("Đang làm")
    }

    @Test fun newsThatComesWhileTheFingerIsDownWaitsForIt() {
        val s = day()
        s.list.scrollToPosition(s.list.adapter!!.itemCount - 1); s.list.scrollBy(0, 5000); s.settle()
        val b = button(s)
        val at = Rect().also { assertTrue(b.getGlobalVisibleRect(it)) }
        fun touch(what: Int) = MotionEvent.obtain(SystemClock.uptimeMillis(), SystemClock.uptimeMillis(), what, at.exactCenterX(), at.exactCenterY(), 0).let { s.a.dispatchTouchEvent(it); it.recycle() }
        touch(MotionEvent.ACTION_DOWN)
        s.store.apply(J("type" to "text", "task" to 10, "text" to "Tin chen ngang"))
        card(s, "rev" to 3, "title" to "Tên khác")
        s.settle()
        assertTrue("drawn anew under the finger", b.isAttachedToWindow && s.texts().none { "Tin chen ngang" in it })
        touch(MotionEvent.ACTION_UP)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(200)); s.settle()
        s.has("Tin chen ngang")
        assertEquals(1, sent(s))
    }
}
