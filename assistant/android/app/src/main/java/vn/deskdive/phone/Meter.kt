package vn.deskdive.phone

import java.text.SimpleDateFormat
import java.util.Locale

// How much of the Claude plan is used and how full a context is, in words.

/** One limit as shown. `pct` is -1 when the last number says nothing any more. */
internal class Meter(val name: String, val pct: Int, val under: String)

internal fun meters(u: Usage?, now: Long) = u?.limits.orEmpty().map { l ->
    val at = SimpleDateFormat(if (l.resets - now < 86_400_000) "HH:mm" else "HH:mm, dd/MM", Locale.ROOT).format(l.resets)
    when {
        l.resets in 1..now -> Meter(l.name, -1, "Đã tính lại từ đầu lúc $at, chờ số mới")
        l.pct < 0 -> Meter(l.name, -1, "Máy tính chưa biết đã dùng bao nhiêu")
        l.resets == 0L -> Meter(l.name, l.pct, "Chưa biết lúc nào tính lại từ đầu")
        else -> Meter(l.name, l.pct, "Tính lại từ đầu lúc $at, còn ${left(l.resets - now)}")
    }
}

private fun left(ms: Long) = (ms / 60_000).let { m -> if (m < 60) "${maxOf(m, 1)} phút" else if (m < 48 * 60) "${m / 60} giờ" + (if (m % 60 > 0) " ${m % 60} phút" else "") else "${m / 1440} ngày" }

/** The line under the bars: how old the numbers are, or why there are none. True when something is wrong. */
internal fun usageWord(u: Usage?, pc: Computer, asked: Long, now: Long): Pair<String, Boolean> {
    val none = u == null || u.limits.isEmpty()
    // The computer may need half a minute to look it up.
    val silent = asked > (u?.got ?: 0)
    val old = pc.at > 0 && older(pc.version, "0.3.1")
    val time = u?.at?.let { SimpleDateFormat(if (now - it < 86_400_000) "HH:mm" else "HH:mm, dd/MM", Locale.ROOT).format(it) }
    return when {
        none && u?.note?.isNotEmpty() == true && !silent -> "Chưa biết: ${u.note}" to true
        none && old -> "Trợ lý trên máy tính đang là bản ${pc.version}, chưa xem được lượt dùng. Cần bản 0.3.1 trở lên." to true
        silent && now - asked < 40_000 -> (if (none) "Đang hỏi máy tính…" else "Số lúc $time. Đang hỏi số mới…") to false
        none -> "Máy tính chưa trả lời nên chưa biết đã dùng bao nhiêu." to true
        silent -> "Số cũ lúc $time. Máy tính chưa gửi số mới." to true
        u!!.note.isNotEmpty() -> "Số cũ lúc $time. ${u.note}" to true
        else -> "Số lúc $time." to (now - u.at > STALE)
    }
}

/** Numbers this old are shown without their colour. */
internal const val STALE = 3_600_000L

internal fun older(a: String, b: String): Boolean {
    val (x, y) = listOf(a, b).map { v -> v.split('.').map { it.takeWhile(Char::isDigit).toIntOrNull() ?: 0 } }
    return (0..2).map { x.getOrElse(it) { 0 }.compareTo(y.getOrElse(it) { 0 }) }.firstOrNull { it != 0 }?.let { it < 0 } ?: false
}

/** "63% · 126k/200k · Opus 4.5" */
internal fun Room.words() = listOf(
    if (pct >= 0) "$pct%" else "", if (used <= 0) "" else if (max > 0) "${short(used)}/${short(max)}" else "${short(used)} token", model(model),
).filter(String::isNotEmpty).joinToString(" · ")

private fun short(n: Long) = if (n < 1000) "$n" else if (n < 999_500) "${(n + 500) / 1000}k" else "%.1fM".format(Locale.ROOT, n / 1e6).replace(".0M", "M")

private fun model(s: String) = Regex("claude-([a-z]+)-(\\d+)(?:-(\\d{1,2}))?(?:-\\d{8})?(?:\\[.*])?").matchEntire(s)
    ?.let { m -> m.groupValues[1].replaceFirstChar(Char::uppercase) + " " + listOf(m.groupValues[2], m.groupValues[3]).filter(String::isNotEmpty).joinToString(".") } ?: s
