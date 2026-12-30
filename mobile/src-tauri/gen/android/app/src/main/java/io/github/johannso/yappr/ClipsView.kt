package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import kotlin.math.roundToInt

/** What was copied lately, where the keys were. */
@SuppressLint("ViewConstructor")
class ClipsView(
  context: Context,
  private val look: Theme,
  /** Something was copied that isn't kept, such as a password. */
  private val hidden: () -> Boolean,
  private val onPaste: (String) -> Unit,
  private val onPasteHidden: () -> Unit,
  private val onDelete: (Typing.Clip) -> Unit,
  private val onBack: () -> Unit,
) : LinearLayout(context) {
  private val rows = LinearLayout(context).apply { orientation = VERTICAL }

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  init {
    orientation = VERTICAL
    addView(ScrollView(context).apply { addView(rows) }, LayoutParams(-1, 0, 1f))
    val below = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
    val back = line("ABC", look.ink2).apply {
      gravity = Gravity.CENTER
      background = pressed(null)
      contentDescription = context.getString(R.string.keyboard_letters)
      setOnClickListener { onBack() }
    }
    below.addView(back, LayoutParams(dp(52), dp(44)))
    below.addView(line(context.getString(R.string.keyboard_clips_kept), look.ink3).apply {
      textSize = 13f
      gravity = Gravity.CENTER
    }, LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(52) })
    addView(below, LayoutParams(-1, dp(46)))
    show()
  }

  private fun pressed(under: GradientDrawable?) =
    RippleDrawable(ColorStateList.valueOf(look.selected), under, round(look.ink))

  private fun round(color: Int) = GradientDrawable().apply {
    cornerRadius = dp(12).toFloat()
    setColor(color)
  }

  private fun line(what: String, color: Int) = TextView(context).apply {
    text = what
    textSize = 15f
    typeface = Fonts.text(context)
    setTextColor(color)
  }

  private fun show() {
    rows.removeAllViews()
    if (hidden()) {
      add(context.getString(R.string.keyboard_clip_hidden), look.ink3, onPasteHidden)
    }
    val clips = Typing.clips()
    if (clips.isEmpty() && !hidden()) {
      rows.addView(line(context.getString(R.string.keyboard_no_clips), look.ink3).apply {
        gravity = Gravity.CENTER
        setPadding(dp(16), dp(48), dp(16), 0)
      }, LayoutParams(-1, -2))
    }
    for (clip in clips) {
      val row = add(clip.text.trim(), look.ink) { onPaste(clip.text) }
      val pin = icon(
        R.drawable.ic_keyboard_pin, if (clip.pinned) R.string.keyboard_unpin else R.string.keyboard_pin,
        if (clip.pinned) look.accentInk else look.ink3,
      ) { Typing.pin(clip, !clip.pinned, ::show) }
      row.addView(pin, LayoutParams(dp(44), dp(44)))
      val delete = icon(R.drawable.ic_keyboard_close, R.string.keyboard_backspace, look.ink3) {
        onDelete(clip)
        Typing.delete(clip, ::show)
      }
      row.addView(delete, LayoutParams(dp(44), dp(44)))
    }
  }

  private fun add(what: String, color: Int, onTap: () -> Unit): LinearLayout {
    val row = LinearLayout(context).apply {
      gravity = Gravity.CENTER_VERTICAL
      background = pressed(round(look.raised))
      minimumHeight = dp(48)
      setOnClickListener {
        Feel.tap(it)
        onTap()
      }
    }
    // Only its beginning, since nobody reads a whole letter here.
    val text = line(what.take(200), color).apply {
      maxLines = 2
      ellipsize = TextUtils.TruncateAt.END
      setPadding(dp(14), dp(8), dp(6), dp(8))
    }
    row.addView(text, LayoutParams(0, -2, 1f))
    rows.addView(row, LayoutParams(-1, -2).apply { setMargins(dp(3), dp(3), dp(3), dp(3)) })
    return row
  }

  private fun icon(icon: Int, label: Int, color: Int, onTap: () -> Unit): View =
    ImageButton(context).apply {
      setImageResource(icon)
      imageTintList = ColorStateList.valueOf(color)
      background = pressed(null)
      contentDescription = context.getString(label)
      setOnClickListener {
        Feel.tap(it)
        onTap()
      }
    }
}
