package io.github.johannso.yappr

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.TextView
import kotlin.math.roundToInt

/** What the globe offers: one language or all, for typing and for speaking. */
class LanguagePopup(
  private val context: Context,
  private val look: Theme,
  choices: List<Typing.Choice>,
  private val onChoose: (Typing.Choice) -> Unit,
) {
  private val rows = LinearLayout(context).apply {
    orientation = LinearLayout.VERTICAL
    setPadding(dp(4), dp(4), dp(4), dp(4))
    background = round(look.float, 14)
  }
  // With the focus, a tap beside it closes it.
  private val popup = PopupWindow(rows, -2, -2, true)

  init {
    choices.forEach { rows.addView(row(it), LinearLayout.LayoutParams(-1, dp(46))) }
    popup.elevation = dp(8).toFloat()
  }

  private fun dp(value: Int) = (value * context.resources.displayMetrics.density).roundToInt()

  private fun round(color: Int, corner: Int) = GradientDrawable().apply {
    cornerRadius = dp(corner).toFloat()
    setColor(color)
  }

  private fun line(what: String, size: Float, color: Int) = TextView(context).apply {
    text = what
    textSize = size
    typeface = Fonts.text(context)
    maxLines = 1
    setTextColor(color)
  }

  private fun row(choice: Typing.Choice) = LinearLayout(context).apply {
    gravity = Gravity.CENTER_VERTICAL
    background = RippleDrawable(ColorStateList.valueOf(look.selected), null, round(look.ink, 12))
    setPadding(dp(10), 0, dp(14), 0)
    val check = ImageView(context).apply {
      setImageResource(R.drawable.ic_keyboard_check)
      imageTintList = ColorStateList.valueOf(look.accentInk)
      visibility = if (choice.chosen) View.VISIBLE else View.INVISIBLE
    }
    addView(check, LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(10) })
    val name = line(choice.name, 16f, look.ink)
    addView(name, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = dp(24) })
    addView(line(choice.keys, 13f, look.ink3))
    isSelected = choice.chosen
    setOnClickListener {
      Feel.tap(it)
      popup.dismiss()
      if (!choice.chosen) onChoose(choice)
    }
  }

  /** Right above the globe, or as near as the screen allows. */
  fun showOver(keys: KeysView) {
    val globe = keys.globe() ?: return
    rows.measure(View.MeasureSpec.UNSPECIFIED, View.MeasureSpec.UNSPECIFIED)
    val place = IntArray(2).also(keys::getLocationInWindow)
    val most = keys.rootView.width - rows.measuredWidth - dp(4)
    popup.showAtLocation(
      keys, Gravity.NO_GRAVITY,
      (place[0] + globe.left).coerceIn(dp(4), maxOf(dp(4), most)),
      place[1] + globe.top - rows.measuredHeight - dp(4),
    )
  }

  fun dismiss() = popup.dismiss()
}
