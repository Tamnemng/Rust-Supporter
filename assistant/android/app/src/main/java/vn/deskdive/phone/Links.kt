package vn.deskdive.phone

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.text.Spannable
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.URLSpan
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.TextView

/** An address in a text. It keeps the look of a system link, and opens nothing but web pages. */
internal class Web(url: String) : URLSpan(url) {
    override fun onClick(v: View) { (v.context as? Activity)?.browse(url) }
}

/** Finds web addresses, also those without "https://", as Slack's notifications write them. */
internal object Links {
    private const val PATH = "[^\\s<>\"`|“”]*"
    private val ANY = Regex("(?i:https?://)[^\\s<>\"`|“”]+|" +
        "(?<![\\p{L}\\p{N}_@./\\\\#$%&~+-])((?:[A-Za-z0-9][A-Za-z0-9-]{0,62}\\.)+([a-z]{2,6}))(?::\\d{2,5})?(?![\\p{L}\\p{N}_@-])(?!\\.[\\p{L}\\p{N}_])((?:[/?#]$PATH)?)")
    /** Endings that are enough by themselves. */
    private val SURE = setOf("com", "net", "org", "vn", "edu", "gov")
    /** Endings that are words in code too, so they need more: a path, or a third name in front. */
    private val MORE = setOf("io", "dev", "app", "ai", "cloud")
    private val WITH_PATH = SURE + MORE + setOf("co", "me", "info", "biz", "tech", "site", "online", "store", "xyz", "us", "uk", "jp", "kr", "cn", "sg", "eu", "de",
        "fr", "au", "ca", "tv", "ly", "gl", "gle", "be", "so", "page", "pro", "asia", "live", "link", "blog", "news")
    private val PACKAGE = setOf("com", "org", "net", "vn", "io", "android", "java", "javax", "this")
    private val TECH = setOf("asp.net", "vb.net", "ado.net", "ml.net")

    /** Where each address stands in the text, and where it leads. */
    fun find(s: String): List<Pair<IntRange, String>> = ANY.findAll(s).mapNotNull { m ->
        val (host, end, path) = m.destructured
        val text = trim(m.value)
        when {
            host.isEmpty() -> text.takeIf { it.substringAfter("://").isNotEmpty() }
            !isHost(host, end, path.isNotEmpty()) -> null
            else -> "https://$text"
        }?.let { m.range.first until m.range.first + text.length to it }
    }.toList()

    private fun isHost(host: String, end: String, path: Boolean): Boolean {
        val names = host.split('.')
        if (names[0] in PACKAGE && end !in listOf("com", "net", "org")) return false // vn.deskdive.app
        return if (path || names[0] == "www") end in WITH_PATH else end in SURE && host.lowercase() !in TECH || end in MORE && names.size > 2
    }

    /** The whole of `s` as an address, or null when it is none. */
    fun address(s: String) = find(s).singleOrNull()?.takeIf { it.first.first == 0 && it.first.last == s.length - 1 }?.second

    /** Without the marks of the sentence around it. A bracket stays when it was opened inside. */
    fun trim(s: String): String {
        var t = s
        while (t.isNotEmpty()) {
            val open = when (t.last()) { ')' -> '('; ']' -> '['; '}' -> '{'; in ".,;:!?*'’…" -> ' '; else -> return t }
            if (open != ' ' && t.count { it == open } >= t.count { it == t.last() }) return t
            t = t.dropLast(1)
        }
        return t
    }

    /** Makes the addresses in `o` that are not links yet into links. */
    fun mark(o: Spannable) = o.also {
        for ((at, url) in find(o.toString()))
            if (o.getSpans(at.first, at.last + 1, URLSpan::class.java).isEmpty()) o.setSpan(Web(url), at.first, at.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }

    fun of(s: CharSequence) = (s as? Spanned)?.getSpans(0, s.length, Web::class.java).orEmpty().toList()
}

internal fun Activity.browse(url: String) {
    val to = Uri.parse(url).normalizeScheme()
    if (to.scheme != "http" && to.scheme != "https") return
    try { startActivity(Intent(Intent.ACTION_VIEW, to).addCategory(Intent.CATEGORY_BROWSABLE).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    catch (_: ActivityNotFoundException) { android.widget.Toast.makeText(this, "Điện thoại không có trình duyệt để mở link này", android.widget.Toast.LENGTH_LONG).show() }
}

/** How long a finger has to stay in its place, in ms, or longer when the phone is set so. */
internal val HOLD get() = maxOf(800L, ViewConfiguration.getLongPressTimeout().toLong())

/** Shows a text whose links can be tapped. Everything beside them still belongs to the row. */
@SuppressLint("ClickableViewAccessibility") // a screen reader opens links through the spans
internal fun TextView.web(s: CharSequence) {
    val links = Links.of(s).isNotEmpty()
    setText(s, if (links) TextView.BufferType.SPANNABLE else TextView.BufferType.NORMAL)
    setLinkTextColor(context.getColor(R.color.accent))
    setOnTouchListener(if (links) Finger(this) else null)
}

/**
 * A finger on a link. Android's own LinkMovementMethod would take every touch away from the row, and open the link
 * after a long press as well.
 */
private class Finger(private val v: TextView) : View.OnTouchListener {
    private var on: Web? = null
    private var glow: BackgroundColorSpan? = null
    private var x = 0f
    private var y = 0f
    private val hold = Runnable {
        val url = on?.url ?: return@Runnable
        leave()
        v.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        (v.context as? MainActivity)?.linkMenu(url)
    }

    override fun onTouch(view: View, e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                leave()
                // Lines are lower than a fingertip.
                val near = v.context.dp(8)
                val web = at(e.x, e.y) ?: at(e.x, e.y - near) ?: at(e.x, e.y + near) ?: return false
                on = web; x = e.x; y = e.y
                (v.text as? Spannable)?.let { t -> glow = BackgroundColorSpan(v.context.getColor(R.color.line)).also { t.setSpan(it, t.getSpanStart(web), t.getSpanEnd(web), 0) } }
                v.postDelayed(hold, HOLD)
            }
            MotionEvent.ACTION_MOVE -> if (maxOf(Math.abs(e.x - x), Math.abs(e.y - y)) > ViewConfiguration.get(v.context).scaledTouchSlop) leave()
            MotionEvent.ACTION_UP -> { val web = on; leave(); web?.onClick(v) }
            MotionEvent.ACTION_CANCEL -> leave()
        }
        return true
    }

    private fun leave() {
        on = null
        v.removeCallbacks(hold)
        glow?.let { (v.text as? Spannable)?.removeSpan(it) }
        glow = null
    }

    private fun at(x: Float, y: Float): Web? {
        val l = v.layout ?: return null
        val top = y - v.totalPaddingTop + v.scrollY
        val left = x - v.totalPaddingLeft + v.scrollX
        if (top < 0 || top > l.height) return null
        val line = l.getLineForVertical(top.toInt())
        if (left < l.getLineLeft(line) || left > l.getLineRight(line)) return null
        val i = l.getOffsetForHorizontal(line, left)
        return (v.text as? Spanned)?.getSpans(i, i, Web::class.java)?.firstOrNull()
    }
}
