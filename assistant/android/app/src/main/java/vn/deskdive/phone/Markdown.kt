package vn.deskdive.phone

import android.content.Context
import android.graphics.Typeface
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.*
import android.util.LruCache
import java.text.Normalizer

/** A piece of an answer. Code (tables too) scrolls sideways instead of wrapping. */
internal class Block(val text: CharSequence, val code: Boolean)

/** The light markdown Claude writes. Made off the main thread and kept, so scrolling only shows it. */
internal class Markdown(private val c: Context) {
    private val kept = LruCache<String, List<Block>>(400)

    fun blocks(s: String): List<Block> = kept.get(s) ?: parse(s).also { kept.put(s, it) }

    /** Someone else's words: exactly as written, only links can be tapped. */
    fun plain(s: String): List<Block> = kept.get("\u0000$s") ?: listOf(Block(Links.mark(SpannableStringBuilder(s)), false)).also { kept.put("\u0000$s", it) }
    fun links(s: String) = plain(s)[0].text

    private fun parse(s: String): List<Block> {
        val out = mutableListOf<Block>()
        val para = SpannableStringBuilder()
        fun flush() {
            if (para.endsWith("\n")) para.delete(para.length - 1, para.length)
            if (para.isNotBlank()) out += Block(Links.mark(SpannableStringBuilder(para)), false)
            para.clear()
        }
        val lines = s.replace("\r", "").trim('\n').split('\n')
        var i = 0
        while (i < lines.size) {
            val l = lines[i++]
            val t = l.trim()
            val item = ITEM.matchEntire(l)
            val head = HEAD.matchEntire(t)
            if (para.isNotEmpty() && t.isNotEmpty()) para.append('\n')
            val from = para.length
            fun span(vararg x: Any) = x.forEach { para.setSpan(it, from, para.length, FLAG) }
            when {
                t.isEmpty() -> flush()
                t.startsWith("```") -> {
                    flush()
                    val end = (i until lines.size).firstOrNull { lines[it].trim().startsWith("```") } ?: lines.size
                    lines.subList(i, end).joinToString("\n").takeIf { it.isNotBlank() }?.let { out += Block(Links.mark(SpannableStringBuilder(it)), true) }
                    i = end + 1
                }
                t.startsWith("|") && i < lines.size && RULE.matches(lines[i].trim()) -> {
                    flush()
                    val end = (i until lines.size).firstOrNull { !lines[it].trim().startsWith("|") } ?: lines.size
                    out += Block(Links.mark(table(listOf(l) + lines.subList(i + 1, end))), true)
                    i = end
                }
                head != null -> {
                    if (from > 0) flush()
                    val at = para.length
                    inline(head.groupValues[2], para)
                    para.setSpan(StyleSpan(Typeface.BOLD), at, para.length, FLAG)
                    para.setSpan(RelativeSizeSpan(if (head.groupValues[1].length < 3) 1.18f else 1.06f), at, para.length, FLAG)
                    flush()
                }
                BREAK.matches(t) -> flush()
                item != null -> {
                    val (gap, mark, words) = item.destructured
                    para.append(if (mark.length > 1) "$mark " else "•  ")
                    inline(words, para)
                    val left = c.dp((gap.length * 7).coerceAtMost(42))
                    span(LeadingMarginSpan.Standard(left, left + c.dp(if (mark.length > 1) 20 else 14)))
                }
                t.startsWith(">") -> { inline(t.drop(1).trim(), para); span(QuoteSpan(c.getColor(R.color.accent))) }
                else -> inline(t, para)
            }
        }
        flush()
        return out
    }

    private fun inline(s: String, o: SpannableStringBuilder) {
        var at = 0
        for (m in INLINE.findAll(s)) {
            o.append(s, at, m.range.first)
            at = m.range.last + 1
            val from = o.length
            fun span(vararg x: Any) = x.forEach { o.setSpan(it, from, o.length, FLAG) }
            val (code, bold, name, link, slant) = m.destructured
            when {
                code.isNotEmpty() -> {
                    o.append(code)
                    span(TypefaceSpan("monospace"), BackgroundColorSpan(c.getColor(R.color.card)), RelativeSizeSpan(.93f))
                }
                bold.isNotEmpty() -> { inline(bold, o); span(StyleSpan(Typeface.BOLD)) }
                // The address stays readable: words alone could hide where a link goes.
                link.isNotEmpty() -> {
                    val url = Links.address(link)
                    val says = name.replace("**", "").replace("`", "")
                    if (url == null) o.append(m.value) else { o.append(if (says == link || Links.address(says) == url) says else "$says ($link)"); span(Web(url)) }
                }
                slant.isNotEmpty() -> { inline(slant, o); span(StyleSpan(Typeface.ITALIC)) }
                else -> Links.trim(m.value).let { o.append(it); at = m.range.first + it.length }
            }
        }
        if (at < s.length) o.append(s, at, s.length)
    }

    private fun table(lines: List<String>): Spannable {
        val rows = lines.map { l ->
            l.trim().trim('|').split('|').map { Normalizer.normalize(it.trim().replace("**", "").replace("`", ""), Normalizer.Form.NFC) }
        }
        val wide = IntArray(rows.maxOf { it.size }) { k -> rows.maxOf { it.getOrElse(k) { "" }.length } }
        val text = rows.map { r -> wide.indices.joinToString("  ") { r.getOrElse(it) { "" }.padEnd(wide[it]) }.trimEnd() }
        return SpannableStringBuilder(text.joinToString("\n")).apply { setSpan(StyleSpan(Typeface.BOLD), 0, text[0].length, FLAG) }
    }

    private companion object {
        const val FLAG = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        val HEAD = Regex("(#{1,6})\\s+(.*)")
        val ITEM = Regex("(\\s*)([-*+]|\\d{1,3}[.)])\\s+(.*)")
        val RULE = Regex("\\|?[\\s:|-]*-[\\s:|-]*")
        val BREAK = Regex("([-*_])(\\s*\\1){2,}")
        val INLINE = Regex("`([^`]+)`|\\*\\*(.+?)\\*\\*|\\[([^\\]]+)]\\(((?:https?://|[A-Za-z0-9-]+(?:\\.[A-Za-z0-9-]+)+)(?:[^\\s()]++|\\([^\\s()]*\\))*)\\)|(?<![\\w*])\\*([^\\s*](?:[^*]*[^\\s*])?)\\*(?![\\w*])|https?://[^\\s<>`]+")
    }
}
