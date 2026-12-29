package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.InputType
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import kotlin.math.roundToInt

/**
 * The Yappr keyboard: the dots and a button to talk, where the letters would
 * be. What it hears is typed into the focused text field.
 */
class YapprKeyboardService : InputMethodService() {
  private val main = Handler(Looper.getMainLooper())
  private lateinit var dictation: Dictation
  /** A line that is shown for a moment instead of the usual one. */
  private var notice: String? = null
  private val clearNotice = Runnable { notice = null; render() }

  private var status: TextView? = null
  private var dots: DotsView? = null
  private var talk: TextView? = null
  private var cancel: ImageButton? = null
  private var look = Theme.dark

  override fun onCreate() {
    super.onCreate()
    dictation = Dictation(this, Phone.Place.KEYBOARD, ::render, ::say, ::type)
  }

  // Views

  private fun dp(value: Float) = (value * resources.displayMetrics.density).roundToInt()
  private fun dp(value: Int) = dp(value.toFloat())

  private fun round(color: Int, radius: Int) = GradientDrawable().apply {
    cornerRadius = dp(radius).toFloat()
    setColor(color)
  }

  private fun key(icon: Int, label: Int, onTap: () -> Unit) = ImageButton(this).apply {
    setImageResource(icon)
    imageTintList = ColorStateList.valueOf(look.ink2)
    background = round(look.raised, 23)
    contentDescription = getString(label)
    setOnClickListener {
      it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
      onTap()
    }
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onCreateInputView(): View {
    look = Theme.of(this)
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(look.panel)
    }
    // Room for the gesture bar where the keyboard is drawn behind it.
    root.setOnApplyWindowInsetsListener { view, insets ->
      val bottom = if (Build.VERSION.SDK_INT >= 30) {
        insets.getInsets(android.view.WindowInsets.Type.systemBars()).bottom
      } else {
        @Suppress("DEPRECATION") insets.systemWindowInsetBottom
      }
      view.setPadding(dp(8), dp(8), dp(8), dp(8) + bottom)
      insets
    }

    val field = FrameLayout(this).apply { background = round(look.field, 28) }
    dots = DotsView(this, look).also {
      field.addView(
        it,
        FrameLayout.LayoutParams(-1, dp(98), Gravity.TOP).apply {
          topMargin = dp(10)
          marginStart = dp(12)
          marginEnd = dp(12)
        },
      )
    }
    status = TextView(this).apply {
      textSize = 14f
      typeface = Fonts.text(context)
      setTextColor(look.ink2)
      gravity = Gravity.CENTER
      maxLines = 2
      accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    }
    field.addView(
      status,
      FrameLayout.LayoutParams(-1, dp(42), Gravity.BOTTOM).apply {
        bottomMargin = dp(4)
        marginStart = dp(16)
        marginEnd = dp(16)
      },
    )
    cancel = key(R.drawable.ic_keyboard_close, R.string.keyboard_cancel) { dictation.cancel() }
    field.addView(
      cancel,
      FrameLayout.LayoutParams(dp(44), dp(44), Gravity.TOP or Gravity.END).apply {
        topMargin = dp(8)
        marginEnd = dp(8)
      },
    )
    root.addView(field, LinearLayout.LayoutParams(-1, dp(156)))

    talk = TextView(this).apply {
      textSize = 18f
      typeface = Fonts.display(context)
      gravity = Gravity.CENTER
      setOnTouchListener { view, event -> onTalk(view, event) }
      // For those who don't use their fingers on the screen itself.
      setOnClickListener {
        if (dictation.phase == Dictation.Phase.RECORDING) dictation.stop() else begin()
      }
    }
    root.addView(talk, LinearLayout.LayoutParams(-1, dp(60)).apply { topMargin = dp(8) })

    val switch = key(R.drawable.ic_keyboard_keyboard, R.string.keyboard_switch) { switchKeyboard() }
    switch.setOnLongClickListener {
      getSystemService(InputMethodManager::class.java).showInputMethodPicker()
      true
    }
    val space = TextView(this).apply {
      text = getString(R.string.keyboard_space)
      textSize = 14f
      typeface = Fonts.text(context)
      gravity = Gravity.CENTER
      setTextColor(look.ink3)
      background = round(look.raised, 23)
      setOnClickListener {
        it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        currentInputConnection?.commitText(" ", 1)
      }
    }
    val enter = key(R.drawable.ic_keyboard_enter, R.string.keyboard_enter) { pressEnter() }
    val row = LinearLayout(this)
    val gap = dp(6)
    row.addView(switch, LinearLayout.LayoutParams(dp(56), dp(46)))
    row.addView(space, LinearLayout.LayoutParams(0, dp(46), 1f).apply { marginStart = gap })
    row.addView(backspace(), LinearLayout.LayoutParams(dp(56), dp(46)).apply { marginStart = gap })
    row.addView(enter, LinearLayout.LayoutParams(dp(56), dp(46)).apply { marginStart = gap })
    root.addView(row, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(8) })

    render()
    return root
  }

  /** Deletes when touched, and goes on while it's held. */
  @SuppressLint("ClickableViewAccessibility")
  private fun backspace(): View {
    val key = key(R.drawable.ic_keyboard_backspace, R.string.keyboard_backspace) {}
    val repeat = object : Runnable {
      override fun run() {
        deleteBackward()
        main.postDelayed(this, 50)
      }
    }
    key.setOnTouchListener { view, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          deleteBackward()
          main.postDelayed(repeat, 400)
        }
        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> main.removeCallbacks(repeat)
      }
      true
    }
    return key
  }

  /** Draws how things are. Whatever changes them calls this. */
  private fun render() {
    val talk = talk ?: return
    val phase = dictation.phase
    val name = Phone.computer ?: getString(R.string.your_computer)
    status?.text = notice ?: when {
      phase == Dictation.Phase.RECORDING -> getString(R.string.listening)
      phase == Dictation.Phase.WRITING -> getString(R.string.writing)
      isPassword() -> getString(R.string.keyboard_password)
      Phone.link == "unpaired" -> getString(R.string.unpaired)
      Phone.link == "not-paired" || Phone.link == "wrong-computer" ->
        getString(R.string.pair_again, name)
      Phone.link == "phone-too-old" -> getString(R.string.phone_too_old)
      Phone.link == "computer-too-old" -> getString(R.string.computer_too_old, name)
      !dictation.microphoneAllowed() -> getString(R.string.needs_microphone)
      Phone.link == "connecting" -> getString(R.string.connecting, name)
      Phone.link == "off" -> getString(R.string.computer_off, name)
      else -> getString(R.string.appears_here)
    }
    dots?.scene = when (phase) {
      Dictation.Phase.RECORDING -> DotsView.Scene.VOICE
      Dictation.Phase.WRITING -> DotsView.Scene.WRITING
      else -> DotsView.Scene.IDLE
    }
    val recording = phase == Dictation.Phase.RECORDING
    talk.text = getString(
      when {
        recording -> R.string.done
        dictation.needsApp() -> R.string.open_yappr
        else -> R.string.hold_and_speak
      },
    )
    talk.background = round(if (recording) look.live else look.ink, 30)
    talk.setTextColor(look.panel)
    talk.alpha = if (phase == Dictation.Phase.WRITING || isPassword()) 0.4f else 1f
    cancel?.visibility =
      if (phase == Dictation.Phase.IDLE) View.INVISIBLE else View.VISIBLE
  }

  private fun say(message: String) {
    if (!onScreen) {
      Toast.makeText(this, message, Toast.LENGTH_LONG).show()
      return
    }
    notice = message
    main.removeCallbacks(clearNotice)
    main.postDelayed(clearNotice, 4000)
    render()
  }

  // Lifecycle

  override fun onWindowShown() {
    super.onWindowShown()
    setOnScreen(true)
    dictation.open()
    render()
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    render()
  }

  override fun onWindowHidden() {
    super.onWindowHidden()
    setOnScreen(false)
    notice = null
    dictation.close()
  }

  override fun onDestroy() {
    dictation.close()
    Phone.listen(Phone.Place.KEYBOARD, null)
    setOnScreen(false)
    super.onDestroy()
  }

  // Android hides on-screen keyboards while a physical one is attached. This
  // one isn't a substitute for it, so it shows anyway.
  override fun onEvaluateInputViewShown(): Boolean {
    super.onEvaluateInputViewShown()
    return true
  }

  override fun onEvaluateFullscreenMode() = false

  // Talking

  private var pressedAt = 0L
  /** This press began the recording, so letting go may end it. */
  private var began = false

  /** Held, it records until it's let go. Tapped, until the next tap. */
  private fun onTalk(view: View, event: MotionEvent): Boolean {
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        pressedAt = SystemClock.elapsedRealtime()
        began = dictation.phase != Dictation.Phase.RECORDING &&
          !dictation.justStopped(event.eventTime) && begin()
      }
      MotionEvent.ACTION_UP -> {
        val held = SystemClock.elapsedRealtime() - pressedAt > TAP
        if (dictation.phase == Dictation.Phase.RECORDING && (held || !began)) dictation.stop()
      }
      MotionEvent.ACTION_CANCEL -> if (began) dictation.stop()
    }
    return true
  }

  private fun begin(): Boolean {
    if (dictation.phase == Dictation.Phase.WRITING || isPassword()) return false
    if (dictation.needsApp()) {
      openApp()
      return false
    }
    main.removeCallbacks(clearNotice)
    notice = null
    return dictation.start(private = isPrivate())
  }

  /** Nothing that is said aloud should become a password. */
  private fun isPassword(): Boolean {
    val type = currentInputEditorInfo?.inputType ?: return false
    val variation = type and InputType.TYPE_MASK_VARIATION
    return when (type and InputType.TYPE_MASK_CLASS) {
      InputType.TYPE_CLASS_TEXT -> variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
        variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD ||
        variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
      InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
      else -> false
    }
  }

  /** The app asks for nothing to be remembered, as in a private tab. */
  private fun isPrivate() = (currentInputEditorInfo?.imeOptions ?: 0) and
    EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0

  // Typing

  private fun type(text: String): Boolean {
    if (!onScreen || isPassword()) return false
    val input = currentInputConnection ?: return false
    return input.commitText(Words.spaced(text, input.getTextBeforeCursor(1, 0)?.lastOrNull()), 1)
  }

  private fun deleteBackward() {
    val input = currentInputConnection ?: return
    if (!input.getSelectedText(0).isNullOrEmpty()) {
      input.commitText("", 1)
    } else {
      // A key press, so the app deletes what it considers one character.
      sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
    }
  }

  private fun pressEnter() {
    val info = currentInputEditorInfo
    val action = (info?.imeOptions ?: 0) and EditorInfo.IME_MASK_ACTION
    val wantsNewline = info == null ||
      info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0 ||
      action == EditorInfo.IME_ACTION_NONE || action == EditorInfo.IME_ACTION_UNSPECIFIED
    if (wantsNewline) {
      sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
    } else {
      currentInputConnection?.performEditorAction(action)
    }
  }

  private fun switchKeyboard() {
    val switched = Build.VERSION.SDK_INT >= 28 && switchToPreviousInputMethod()
    if (!switched) {
      getSystemService(InputMethodManager::class.java).showInputMethodPicker()
    }
  }

  private fun openApp() {
    startActivity(
      Intent(this, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        .putExtra(MainActivity.EXTRA_SETUP, true),
    )
  }

  private fun setOnScreen(shown: Boolean) {
    if (onScreen == shown) return
    onScreen = shown
    onScreenChanged?.invoke()
  }

  companion object {
    /** Shorter than this is a tap. */
    private const val TAP = 350L

    /** Whether this keyboard is the one up. The bubble stays away while it is. */
    @Volatile var onScreen = false
      private set
    var onScreenChanged: (() -> Unit)? = null
  }
}
