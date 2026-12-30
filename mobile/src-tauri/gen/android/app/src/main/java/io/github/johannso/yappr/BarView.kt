package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/**
 * The bar above the keys: words to tap, or a button to paste when there are
 * none, and the microphone. While someone speaks, it shows the dots.
 */
@SuppressLint("ViewConstructor")
class BarView(context: Context, private val look: Theme, private val on: Listener) :
  LinearLayout(context) {
  interface Listener {
    fun onPick(word: String)
    fun onPickEmoji(sign: String)
    /** Held: to never see it again, or to add what was [typed] to the own words. */
    fun onHold(word: String, typed: Boolean)
    fun onPaste()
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
  private val paste = button(R.drawable.ic_keyboard_paste, R.string.keyboard_paste) {
    on.onPaste()
  }
  private val dots = DotsView(context, look)
  private val autofill = AutofillRow(context)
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
  private val question = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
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
      Feel.tap(it)
      onTap()
    }
  }

  init {
    gravity = Gravity.CENTER_VERTICAL
    setPadding(dp(2), dp(2), dp(2), dp(2))
    addView(cancel, LayoutParams(dp(44), dp(44)))

    val middle = FrameLayout(context)
    val whole = { FrameLayout.LayoutParams(-1, -1) }
    middle.addView(words, whole())
    middle.addView(paste, FrameLayout.LayoutParams(dp(52), -1))
    middle.addView(autofill, whole())
    middle.addView(dots, whole().apply { setMargins(dp(4), dp(4), dp(4), dp(4)) })
    middle.addView(question, whole())
    middle.addView(notice, whole().apply { marginStart = dp(8); marginEnd = dp(8) })
    addView(middle, LayoutParams(0, dp(44), 1f))
    addView(talk, LayoutParams(dp(56), dp(44)).apply { marginStart = dp(2) })
  }

  /** The suggestions of a password manager. */
  fun fill(views: List<View>) {
    autofill.views = views
    again()
  }

  /** Asks for a yes. Whatever else is done next is a no. */
  fun ask(text: String, yes: String, onYes: () -> Unit) {
    question.removeAllViews()
    question.addView(
      TextView(context).apply {
        this.text = text
        textSize = 15f
        typeface = Fonts.text(context)
        setTextColor(look.ink)
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.MIDDLE
        setPadding(dp(10), 0, dp(6), 0)
        accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
      },
      LayoutParams(0, -2, 1f),
    )
    question.addView(
      TextView(context).apply {
        this.text = yes
        textSize = 15f
        typeface = Typeface.create(Fonts.text(context), Typeface.BOLD)
        gravity = Gravity.CENTER
        setTextColor(look.ink)
        setPadding(dp(16), 0, dp(16), 0)
        background = pressed(round(look.accentSoft))
        setOnClickListener {
          Feel.tap(it)
          answer()
          onYes()
        }
      },
      LayoutParams(-2, dp(40)),
    )
    question.addView(
      button(R.drawable.ic_keyboard_close, R.string.keyboard_no) { answer() },
      LayoutParams(dp(44), dp(44)),
    )
    again()
  }

  /** The question is over. */
  fun answer() {
    if (question.childCount == 0) return
    question.removeAllViews()
    again()
  }

  private fun word(suggestion: Typing.Suggestion) = TextView(context).apply {
    text = suggestion.text.replace('\n', ' ')
    textSize = if (suggestion.kind == Typing.Kind.EMOJI) 23f else 17f
    val font = Fonts.text(context)
    val next =
      suggestion.kind == Typing.Kind.CORRECTION || suggestion.kind == Typing.Kind.SHORTCUT
    typeface = if (next) Typeface.create(font, Typeface.BOLD) else font
    setTextColor(if (suggestion.kind == Typing.Kind.TYPED) look.ink3 else look.ink)
    gravity = Gravity.CENTER
    maxLines = 1
    // The end of a long word says more than its beginning, which was typed.
    ellipsize = if (suggestion.kind == Typing.Kind.SHORTCUT) {
      TextUtils.TruncateAt.END
    } else {
      TextUtils.TruncateAt.START
    }
    if (suggestion.kind != Typing.Kind.EMOJI) setPadding(dp(6), 0, dp(6), 0)
    background = pressed(if (next) round(look.accentSoft) else null)
    setOnClickListener {
      Feel.tap(it)
      if (suggestion.kind == Typing.Kind.EMOJI) on.onPickEmoji(suggestion.text)
      else on.onPick(suggestion.text)
    }
    if (suggestion.kind != Typing.Kind.EMOJI && suggestion.kind != Typing.Kind.SHORTCUT) {
      setOnLongClickListener {
        on.onHold(suggestion.text, typed = suggestion.kind == Typing.Kind.TYPED)
        true
      }
    }
  }

  var suggestions: List<Typing.Suggestion> = emptyList()
    set(value) {
      field = value
      words.removeAllViews()
      value.forEach {
        val narrow = it.kind == Typing.Kind.EMOJI
        words.addView(word(it), if (narrow) LayoutParams(dp(46), -1) else LayoutParams(0, -1, 1f))
      }
    }

  private var again = {}

  /** Draws how things are. */
  fun show(phase: Dictation.Phase, message: String?, canTalk: Boolean, canPaste: Boolean) {
    again = { show(phase, message, canTalk, canPaste) }
    val recording = phase == Dictation.Phase.RECORDING
    val busy = phase != Dictation.Phase.IDLE
    // Whoever types on while the text is on its way sees their words.
    val listening = recording || busy && suggestions.isEmpty()
    val asking = message == null && !listening && question.childCount > 0
    val usual = message == null && !listening && !asking
    fun View.there(yes: Boolean) { visibility = if (yes) View.VISIBLE else View.GONE }
    cancel.there(busy)
    if (notice.text.toString() != message.orEmpty()) notice.text = message
    notice.there(message != null)
    dots.there(message == null && listening)
    question.there(asking)
    words.there(usual && suggestions.isNotEmpty())
    val filling = usual && suggestions.isEmpty() && autofill.views.isNotEmpty()
    autofill.there(filling)
    paste.there(usual && suggestions.isEmpty() && canPaste && !filling)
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
