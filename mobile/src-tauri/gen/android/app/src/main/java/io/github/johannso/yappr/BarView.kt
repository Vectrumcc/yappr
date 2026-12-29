package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/**
 * The bar above the keys: words to tap, tools when there are none, and the
 * microphone. While someone speaks, it shows the dots.
 */
@SuppressLint("ViewConstructor")
class BarView(context: Context, private val look: Theme, private val on: Listener) :
  LinearLayout(context) {
  interface Listener {
    fun onPick(word: String)
    fun onEmoji()
    fun onPaste()
    fun onSettings()
    fun onSwitch()
    fun onCancel()
    /** Touches on the microphone. */
    fun onTalk(view: View, event: MotionEvent): Boolean
    /** For those who don't use their fingers on the screen itself. */
    fun onTalkClick()
    fun onNotice()
  }

  private val cancel = button(R.drawable.ic_keyboard_close, R.string.keyboard_cancel) {
    on.onCancel()
  }
  private val words = LinearLayout(context)
  private val tools = LinearLayout(context)
  private val paste: View
  private val dots = DotsView(context, look)
  private val notice = TextView(context).apply {
    textSize = 14f
    typeface = Fonts.text(context)
    setTextColor(look.ink2)
    gravity = Gravity.CENTER
    maxLines = 2
    ellipsize = TextUtils.TruncateAt.END
    accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    setOnClickListener { on.onNotice() }
  }
  @SuppressLint("ClickableViewAccessibility")
  private val talk = ImageButton(context).apply {
    setOnTouchListener { view, event -> on.onTalk(view, event) }
    setOnClickListener { on.onTalkClick() }
  }

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  private fun round(color: Int) = GradientDrawable().apply {
    cornerRadius = dp(22).toFloat()
    setColor(color)
  }

  private fun pressed(under: GradientDrawable?) = RippleDrawable(
    ColorStateList.valueOf(look.selected), under, round(look.ink),
  )

  private fun button(icon: Int, label: Int, onTap: () -> Unit) = ImageButton(context).apply {
    setImageResource(icon)
    imageTintList = ColorStateList.valueOf(look.ink2)
    background = pressed(null)
    contentDescription = context.getString(label)
    setOnClickListener {
      it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
      onTap()
    }
  }

  init {
    gravity = Gravity.CENTER_VERTICAL
    setPadding(dp(2), dp(2), dp(2), dp(2))
    addView(cancel, LayoutParams(dp(44), dp(44)))

    paste = button(R.drawable.ic_keyboard_paste, R.string.keyboard_paste) { on.onPaste() }
    val each = LayoutParams(dp(52), dp(44))
    tools.addView(button(R.drawable.ic_keyboard_emoji, R.string.keyboard_emoji) { on.onEmoji() }, each)
    tools.addView(paste, LayoutParams(each))
    tools.addView(
      button(R.drawable.ic_keyboard_settings, R.string.keyboard_settings) { on.onSettings() },
      LayoutParams(each),
    )
    tools.addView(
      button(R.drawable.ic_keyboard_keyboard, R.string.keyboard_switch) { on.onSwitch() },
      LayoutParams(each),
    )

    val middle = FrameLayout(context)
    val whole = { FrameLayout.LayoutParams(-1, -1) }
    middle.addView(words, whole())
    middle.addView(tools, whole())
    middle.addView(dots, whole().apply { setMargins(dp(4), dp(4), dp(4), dp(4)) })
    middle.addView(notice, whole().apply { marginStart = dp(8); marginEnd = dp(8) })
    addView(middle, LayoutParams(0, dp(44), 1f))
    addView(talk, LayoutParams(dp(56), dp(44)).apply { marginStart = dp(2) })
  }

  private fun word(suggestion: Typing.Suggestion) = TextView(context).apply {
    text = suggestion.text
    textSize = 17f
    val font = Fonts.text(context)
    typeface =
      if (suggestion.kind == Typing.Kind.CORRECTION) Typeface.create(font, Typeface.BOLD) else font
    setTextColor(if (suggestion.kind == Typing.Kind.TYPED) look.ink3 else look.ink)
    gravity = Gravity.CENTER
    maxLines = 1
    // The end of a long word says more than its beginning, which was typed.
    ellipsize = TextUtils.TruncateAt.START
    setPadding(dp(6), 0, dp(6), 0)
    background = pressed(
      if (suggestion.kind == Typing.Kind.CORRECTION) round(look.accentSoft) else null,
    )
    setOnClickListener {
      it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
      on.onPick(suggestion.text)
    }
  }

  var suggestions: List<Typing.Suggestion> = emptyList()
    set(value) {
      field = value
      words.removeAllViews()
      value.forEach { words.addView(word(it), LayoutParams(0, -1, 1f)) }
    }

  /** Draws how things are. */
  fun show(phase: Dictation.Phase, message: String?, canTalk: Boolean, canPaste: Boolean) {
    val recording = phase == Dictation.Phase.RECORDING
    val busy = phase != Dictation.Phase.IDLE
    // Whoever types on while the text is on its way sees their words.
    val listening = recording || busy && suggestions.isEmpty()
    fun View.there(yes: Boolean) { visibility = if (yes) View.VISIBLE else View.GONE }
    cancel.there(busy)
    if (notice.text.toString() != message.orEmpty()) notice.text = message
    notice.there(message != null)
    dots.there(message == null && listening)
    words.there(message == null && !listening && suggestions.isNotEmpty())
    tools.there(message == null && !listening && suggestions.isEmpty())
    paste.there(canPaste)
    dots.scene = when (phase) {
      Dictation.Phase.RECORDING -> DotsView.Scene.VOICE
      Dictation.Phase.WRITING -> DotsView.Scene.WRITING
      else -> DotsView.Scene.IDLE
    }
    talk.setImageResource(
      if (recording) R.drawable.ic_keyboard_check else R.drawable.ic_keyboard_mic,
    )
    talk.contentDescription = context.getString(
      if (recording) R.string.keyboard_done else R.string.keyboard_speak,
    )
    talk.background = round(if (recording) look.live else look.ink)
    talk.imageTintList = ColorStateList.valueOf(look.panel)
    talk.alpha = if (canTalk) 1f else 0.4f
  }
}
