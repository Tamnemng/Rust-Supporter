package vn.deskdive.phone

import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.*
import android.widget.*

// The few pieces every screen is built from.

internal const val BAR = LinearLayout.VERTICAL
internal const val FULL = ViewGroup.LayoutParams.MATCH_PARENT
internal const val WRAP = ViewGroup.LayoutParams.WRAP_CONTENT

internal fun Context.dp(n: Int) = (n * resources.displayMetrics.density + .5f).toInt()

internal fun Context.shape(fill: Int, radius: Int = 8, edge: Int = 0) = GradientDrawable().apply {
    setColor(getColor(fill)); cornerRadius = dp(radius).toFloat()
    if (edge != 0) setStroke(dp(1), getColor(edge))
}

/** Shows the touch, on top of `under` if there is one. */
internal fun Context.press(under: Drawable? = null) =
    RippleDrawable(ColorStateList.valueOf(getColor(R.color.line)), under, if (under == null) shape(R.color.ink, 0) else null)

internal fun Context.words(s: CharSequence = "", size: Float = 15f, color: Int = R.color.ink, mono: Boolean = false, bold: Boolean = false, lines: Int = 0) =
    TextView(this).apply {
        text = s; textSize = size; setTextColor(getColor(color))
        typeface = Typeface.create(if (mono) Typeface.MONOSPACE else Typeface.DEFAULT, if (bold) Typeface.BOLD else Typeface.NORMAL)
        if (lines > 0) { maxLines = lines; ellipsize = TextUtils.TruncateAt.END }
    }

internal fun Context.column(vararg views: View) = LinearLayout(this).apply { orientation = BAR; views.forEach(::addView) }
internal fun Context.row() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
internal fun grow() = LinearLayout.LayoutParams(0, WRAP, 1f)
internal fun View.pad(l: Int, t: Int, r: Int = l, b: Int = t) = context.run { setPadding(dp(l), dp(t), dp(r), dp(b)) }
/** An inset background would replace the padding. */
internal fun View.skin(d: Drawable) { val (l, t, r, b) = listOf(paddingLeft, paddingTop, paddingRight, paddingBottom); background = d; setPadding(l, t, r, b) }
internal fun View.show(on: Boolean) { visibility = if (on) View.VISIBLE else View.GONE }

internal fun Context.icon(id: Int, says: String, color: Int = R.color.ink, tap: () -> Unit) = ImageButton(this).apply {
    setImageResource(id); imageTintList = ColorStateList.valueOf(getColor(color)); contentDescription = says
    background = RippleDrawable(ColorStateList.valueOf(getColor(R.color.line)), null, null)
    layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
    setOnClickListener { tap() }
}

/** Small text that acts: 48dp to touch, less to look at. */
internal fun Context.action(s: String, color: Int = R.color.accent, tap: () -> Unit) = Button(this).apply {
    text = s; isAllCaps = false; textSize = 14f; setTextColor(getColor(color)); stateListAnimator = null; maxLines = 1
    typeface = Typeface.DEFAULT_BOLD
    minHeight = dp(48); minimumHeight = dp(48); minWidth = dp(48); minimumWidth = dp(48); pad(12, 0)
    skin(press(InsetDrawable(shape(R.color.card), 0, dp(6), 0, dp(6))))
    setOnClickListener { tap() }
}

/** How much of something is used. */
internal fun Context.gauge(pct: Int, color: Int) = LinearLayout(this).apply {
    background = shape(R.color.line, 3); importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    addView(View(context).apply { background = shape(color, 3) }, LinearLayout.LayoutParams(0, FULL, pct.toFloat()))
    addView(View(context), LinearLayout.LayoutParams(0, FULL, 100f - pct))
}

internal fun heat(pct: Int, full: Int = 90) = if (pct >= full) R.color.alert else if (pct >= full - 20) R.color.accent else R.color.good

internal class Choice(val label: String, val main: Boolean = false, val danger: Boolean = false, val run: () -> Unit)

/** Numbered answers under a question, as in a terminal prompt. */
internal fun Context.choices(all: List<Choice>, on: Boolean = true, before: () -> Unit = {}) = column().apply {
    all.forEachIndexed { i, c ->
        val color = if (c.main) R.color.on_accent else if (c.danger) R.color.alert else R.color.ink
        addView(row().apply {
            minimumHeight = dp(48); pad(14, 8)
            background = press(shape(if (c.main) R.color.accent else R.color.card))
            if (all.size > 1) addView(words("${i + 1}", 13f, if (c.main) R.color.on_accent else R.color.soft, mono = true).apply {
                pad(0, 0, 12, 0); importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            })
            addView(words(c.label, 15f, color, bold = c.main), grow())
            accessibilityDelegate = AsButton
            if (on) setOnClickListener { before(); c.run() } else alpha = .45f
        }, LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = dp(6) })
    }
}

internal object AsButton : View.AccessibilityDelegate() {
    override fun onInitializeAccessibilityNodeInfo(v: View, i: android.view.accessibility.AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(v, i)
        i.className = Button::class.java.name
    }
}

/** Every question the app asks comes up from the bottom, near the thumb. */
internal fun Activity.sheet(title: String, message: String = "", all: List<Choice>, body: View? = null, last: String = "Thôi"): Dialog {
    val d = Dialog(this)
    d.requestWindowFeature(Window.FEATURE_NO_TITLE)
    d.setContentView(ScrollView(this).apply {
        addView(column().apply {
            pad(16, 20, 16, 16)
            addView(words(title, 18f, bold = true))
            if (message.isNotEmpty()) addView(words(message, 15f, R.color.soft).apply { pad(0, 8, 0, 0); setLineSpacing(0f, 1.15f) })
            body?.let { addView(it, LinearLayout.LayoutParams(FULL, WRAP).apply { topMargin = dp(12) }) }
            addView(choices(all + Choice(last) {}) { d.dismiss() }.apply { pad(0, 10, 0, 0) })
        })
    })
    d.window!!.apply {
        setBackgroundDrawable(InsetDrawable(shape(R.color.bg, 14, R.color.line), dp(8)))
        setGravity(Gravity.BOTTOM); setLayout(FULL, WRAP)
        @Suppress("DEPRECATION")
        setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        setWindowAnimations(android.R.style.Animation_InputMethod)
    }
    d.show()
    return d
}

internal fun EditText.typed(f: (String) -> Unit) = addTextChangedListener(object : TextWatcher {
    override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) = Unit
    override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) = Unit
    override fun afterTextChanged(s: Editable) = f(s.toString())
})

internal fun Context.field(says: String, lines: Int = 1) = EditText(this).apply {
    hint = says; textSize = 16f; setTextColor(getColor(R.color.ink)); setHintTextColor(getColor(R.color.soft))
    background = shape(R.color.bg, 8, R.color.line); pad(12, 12); minHeight = dp(48)
    if (lines == 1) isSingleLine = true else { minLines = lines; maxLines = 8; gravity = Gravity.TOP }
}
