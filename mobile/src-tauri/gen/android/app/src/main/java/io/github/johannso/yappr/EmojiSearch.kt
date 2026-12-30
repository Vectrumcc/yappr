package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.widget.HorizontalScrollView
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/** Looking for an emoji: what was found, and below it what the keys wrote. */
@SuppressLint("ViewConstructor")
class EmojiSearch(
  context: Context,
  private val look: Theme,
  private val emojis: Emojis,
  private val onFind: (String, (List<String>) -> Unit) -> Unit,
  private val onType: (String) -> Unit,
  private val onClose: () -> Unit,
) : LinearLayout(context) {
  private var query = ""
  private var found: List<String> = emptyList()
  private val signs = LinearLayout(context)
  private val scroll = HorizontalScrollView(context).apply {
    isHorizontalScrollBarEnabled = false
    addView(signs)
  }
  private val line = TextView(context).apply {
    textSize = 16f
    typeface = Fonts.text(context)
    gravity = Gravity.CENTER_VERTICAL
    maxLines = 1
    ellipsize = TextUtils.TruncateAt.START
    setPadding(dp(16), 0, dp(16), 0)
    background = GradientDrawable().apply { cornerRadius = dp(20).toFloat(); setColor(look.field) }
    accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
  }

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  init {
    orientation = VERTICAL
    addView(scroll, LayoutParams(-1, dp(48)))
    val row = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
    row.addView(line, LayoutParams(0, dp(40), 1f).apply { marginStart = dp(4) })
    val close = ImageButton(context).apply {
      setImageResource(R.drawable.ic_keyboard_close)
      imageTintList = ColorStateList.valueOf(look.ink2)
      background = pressed()
      contentDescription = context.getString(R.string.keyboard_close)
      setOnClickListener { onClose() }
    }
    row.addView(close, LayoutParams(dp(44), dp(44)))
    addView(row, LayoutParams(-1, dp(46)))
    look()
  }

  private fun pressed() = RippleDrawable(
    ColorStateList.valueOf(look.selected),
    null,
    GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(look.ink) },
  )

  // What the keys do

  fun type(text: String) {
    if (query.length < 40) query += text
    look()
  }

  fun delete() {
    query = query.dropLast(1)
    look()
  }

  fun clear() {
    query = ""
    look()
  }

  /** Enter takes the first one. */
  fun first() {
    found.firstOrNull()?.let(onType)
  }

  private fun look() {
    line.text = query.ifEmpty { context.getString(R.string.keyboard_find_emoji) }
    line.setTextColor(if (query.isEmpty()) look.ink3 else look.ink)
    val asked = query
    if (asked.isBlank()) {
      show(emojis.recent())
    } else {
      onFind(asked) { if (query == asked) show(it.filter(Emojis::canDraw).map(emojis::toned)) }
    }
  }

  private fun show(all: List<String>) {
    found = all
    signs.removeAllViews()
    scroll.scrollTo(0, 0)
    if (all.isEmpty() && query.isNotBlank()) {
      signs.addView(
        TextView(context).apply {
          text = context.getString(R.string.keyboard_no_emoji)
          textSize = 15f
          typeface = Fonts.text(context)
          setTextColor(look.ink3)
          gravity = Gravity.CENTER_VERTICAL
          setPadding(dp(16), 0, dp(16), 0)
        },
        LayoutParams(-2, dp(48)),
      )
    }
    all.forEach { sign ->
      val view = TextView(context).apply {
        text = sign
        textSize = 26f
        gravity = Gravity.CENTER
        setTextColor(look.ink)
        background = pressed()
        setOnClickListener {
          it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          onType(sign)
        }
      }
      signs.addView(view, LayoutParams(dp(48), dp(48)))
    }
  }
}
