package io.github.johannso.yappr

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.Toast
import kotlin.math.roundToInt

/**
 * The Yappr keyboard: keys, words above them, and a button to talk. This
 * connects them with the text field. What a key does is decided in Rust, see
 * [Typing], and what becomes of a dictation too, see [Dictation].
 */
class YapprKeyboardService : InputMethodService(), KeysView.Listener, BarView.Listener {
  private val main = Handler(Looper.getMainLooper())
  private lateinit var dictation: Dictation
  /** A line that is shown for a moment instead of the usual one. */
  private var notice: String? = null
  private val clearNotice = Runnable { notice = null; render() }

  private var root: LinearLayout? = null
  private var bar: BarView? = null
  private var keys: KeysView? = null
  private var emoji: EmojiView? = null
  private var look = Theme.dark

  /** The text field, as its app describes it. */
  private var input = 0
  private var options = 0
  private var field = Typing.Field("text", suggest = false, learn = false)
  /** 0 for letters, then the two with symbols. */
  private var page = 0
  /** [Phone.keyboard] when the keys were made. */
  private var settings = ""
  private var writing = false
  private var number = 0L
  /** Where the cursor is, or -1. */
  private var cursor = -1

  override fun onCreate() {
    super.onCreate()
    dictation = Dictation(this, Phone.Place.KEYBOARD, ::render, ::say, ::type)
    Phone.open(this)
  }

  // Views

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  override fun onCreateInputView(): View {
    look = Theme.of(this)
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(look.panel)
      // The letter above a finger is drawn over the bar.
      clipChildren = false
      clipToPadding = false
    }
    // Room for the gesture bar where the keyboard is drawn behind it.
    root.setOnApplyWindowInsetsListener { view, insets ->
      val bottom = if (Build.VERSION.SDK_INT >= 30) {
        insets.getInsets(android.view.WindowInsets.Type.systemBars()).bottom
      } else {
        @Suppress("DEPRECATION") insets.systemWindowInsetBottom
      }
      view.setPadding(dp(3), 0, dp(3), dp(4) + bottom)
      insets
    }
    bar = BarView(this, look, this).also { root.addView(it, LinearLayout.LayoutParams(-1, dp(48))) }
    keys = KeysView(this, look, this).also { root.addView(it, LinearLayout.LayoutParams(-1, -2)) }
    emoji = null
    this.root = root
    showKeys()
    render()
    return root
  }

  /** The keys for this field, page and language. */
  private fun showKeys() {
    settings = Phone.keyboard
    keys?.apply {
      keys = Typing.keys(input, options, page)
      glides = field.suggest
      previews = !isPassword()
      enter = enterIcon()
    }
  }

  private fun turnTo(page: Int) {
    if (this.page == page) return
    this.page = page
    showKeys()
  }

  private fun enterIcon() = when (enterAction()) {
    EditorInfo.IME_ACTION_SEARCH -> R.drawable.ic_keyboard_search
    EditorInfo.IME_ACTION_SEND -> R.drawable.ic_keyboard_send
    EditorInfo.IME_ACTION_GO, EditorInfo.IME_ACTION_NEXT -> R.drawable.ic_keyboard_next
    EditorInfo.IME_ACTION_DONE -> R.drawable.ic_keyboard_check
    else -> R.drawable.ic_keyboard_enter
  }

  /** Draws how things are. Whatever changes them calls this. */
  private fun render() {
    val bar = bar ?: return
    if (settings != Phone.keyboard) reload()
    val phase = dictation.phase
    bar.show(
      phase, notice,
      canTalk = phase != Dictation.Phase.WRITING && !isPassword() && !dictation.needsApp(),
      canPaste = clip() != null,
    )
  }

  /** The language or another setting changed. */
  private fun reload() {
    val text = before()
    perform(Typing.finish())
    showKeys()
    perform(Typing.begin(input, options, text))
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

  override fun onNotice() {
    main.removeCallbacks(clearNotice)
    clearNotice.run()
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
    main.removeCallbacks(lookAgain)
    input = info?.inputType ?: 0
    options = info?.imeOptions ?: 0
    field = Typing.field(input, options)
    cursor = info?.initialSelEnd ?: -1
    // Some apps start over while someone types.
    if (!restarting) {
      page = 0
      showEmoji(false)
    }
    showKeys()
    // A word the app had from before isn't ours any more.
    currentInputConnection?.finishComposingText()
    perform(Typing.begin(input, options, before()))
    render()
  }

  override fun onFinishInputView(finishing: Boolean) {
    main.removeCallbacks(lookAgain)
    perform(Typing.finish())
    Typing.save()
    super.onFinishInputView(finishing)
  }

  override fun onWindowHidden() {
    super.onWindowHidden()
    setOnScreen(false)
    notice = null
    dictation.close()
  }

  override fun onDestroy() {
    main.removeCallbacksAndMessages(null)
    dictation.close()
    Phone.listen(Phone.Place.KEYBOARD, null)
    setOnScreen(false)
    super.onDestroy()
  }

  // Android hides on-screen keyboards while a physical one is attached. Someone
  // may still want to speak, so this one shows anyway.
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
  override fun onTalk(view: View, event: MotionEvent): Boolean {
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

  override fun onTalkClick() {
    if (dictation.phase == Dictation.Phase.RECORDING) dictation.stop() else begin()
  }

  override fun onCancel() = dictation.cancel()

  private fun begin(): Boolean {
    if (dictation.phase == Dictation.Phase.WRITING) return false
    if (isPassword()) {
      say(getString(R.string.keyboard_password))
      return false
    }
    if (dictation.needsApp()) {
      openApp(MainActivity.EXTRA_SETUP)
      return false
    }
    main.removeCallbacks(clearNotice)
    notice = null
    if (!dictation.start(private = isPrivate())) return false
    problem()?.let(::say)
    return true
  }

  /** Why there may be no text soon. The recording is kept. */
  private fun problem(): String? {
    val name = Phone.computer ?: getString(R.string.your_computer)
    return when (Phone.link) {
      "phone-too-old" -> getString(R.string.phone_too_old)
      "computer-too-old" -> getString(R.string.computer_too_old, name)
      "off" -> getString(R.string.computer_off, name)
      else -> null
    }
  }

  /** Nothing that is said aloud should become a password. */
  private fun isPassword() = field.kind == "password" || field.kind == "pin"

  /** The app asks for nothing to be remembered, as in a private tab. */
  private fun isPrivate() = options and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0

  /** What was said, at the cursor. */
  private fun type(text: String): Boolean {
    if (!onScreen || isPassword()) return false
    val input = currentInputConnection ?: return false
    // A word that is being typed stays as it is, and the text comes after it.
    perform(Typing.finish())
    val last = input.getTextBeforeCursor(1, 0)?.lastOrNull()
    if (!input.commitText(Words.spaced(text, last), 1)) return false
    perform(Typing.moved(before(), "", false))
    return true
  }

  // Typing

  private fun before() = currentInputConnection?.getTextBeforeCursor(AROUND, 0)?.toString() ?: ""

  /** Does what Rust says, and looks for words that fit. */
  private fun perform(now: Typing.Now?) {
    now ?: return
    val connection = currentInputConnection
    if (connection != null && now.edits.isNotEmpty()) {
      // What Android tells about the cursor from now on is about this.
      main.removeCallbacks(lookAgain)
      connection.beginBatchEdit()
      for (edit in now.edits) {
        when (edit.what) {
          "compose" -> connection.setComposingText(edit.text, 1)
          "commit" -> connection.commitText(edit.text, 1)
          "delete" -> connection.deleteSurroundingText(edit.count, 0)
          "backspace" -> deleteBackward()
          "resume" -> connection.setComposingRegion(cursor - edit.count, cursor)
        }
      }
      connection.endBatchEdit()
    }
    writing = now.writing
    number = now.number
    keys?.shift = now.shift
    if (!field.suggest) {
      suggested(emptyList())
      return
    }
    Typing.suggest(this) { if (it.number == number) suggested(it.words) }
  }

  private fun suggested(words: List<Typing.Suggestion>) {
    val bar = bar ?: return
    if (words.isEmpty() && bar.suggestions.isEmpty()) return
    bar.suggestions = words
    render()
  }

  override fun onType(text: String, x: Float, y: Float) =
    perform(Typing.press(Typing.Press.TYPE, text, x, y, before()))

  override fun onKey(does: Typing.Does) {
    when (does) {
      Typing.Does.SPACE -> {
        press(Typing.Press.SPACE)
        turnTo(0)
      }
      Typing.Does.ENTER -> {
        press(Typing.Press.ENTER)
        pressEnter()
      }
      Typing.Does.DELETE -> press(Typing.Press.DELETE)
      Typing.Does.SHIFT -> press(Typing.Press.SHIFT)
      Typing.Does.LETTERS -> turnTo(0)
      Typing.Does.SYMBOLS -> turnTo(1)
      Typing.Does.MORE_SYMBOLS -> turnTo(2)
      // The answer comes with the settings, see [render].
      Typing.Does.GLOBE -> Typing.nextLanguage()
      Typing.Does.TYPE -> {}
    }
  }

  private fun press(press: Typing.Press) = perform(Typing.press(press, "", -1f, -1f, before()))

  override fun onHoldGlobe() = showPicker()

  override fun onGlide(path: FloatArray, first: String) {
    val now = Typing.glide(path, before())
    if (now == null || now.edits.isEmpty()) {
      // It was only a careless tap.
      onType(first, -1f, -1f)
    } else {
      perform(now)
    }
  }

  override fun onPick(word: String) = perform(Typing.pick(word, before()))

  override fun onCursor(by: Int) {
    val connection = currentInputConnection ?: return
    perform(Typing.finish())
    val next = if (by < 0) connection.getTextBeforeCursor(2, 0) else connection.getTextAfterCursor(2, 0)
    if (next.isNullOrEmpty()) return
    // Emoji are two of Java's characters, and nobody stops in between.
    val pair = next.length == 2 && Character.isSurrogatePair(next[0], next[1])
    if (cursor < 0) {
      sendDownUpKeyEvents(if (by < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT)
      return
    }
    cursor += if (pair) by * 2 else by
    connection.setSelection(cursor, cursor)
  }

  /** The cursor went somewhere, by a finger or by what was just typed. */
  override fun onUpdateSelection(
    oldStart: Int, oldEnd: Int, newStart: Int, newEnd: Int, wordStart: Int, wordEnd: Int,
  ) {
    super.onUpdateSelection(oldStart, oldEnd, newStart, newEnd, wordStart, wordEnd)
    cursor = newEnd
    main.removeCallbacks(lookAgain)
    val ours = writing && newStart == newEnd && wordEnd == newEnd
    // News about what was typed before may come late. What isn't corrected soon
    // is true.
    if (!ours) main.postDelayed(lookAgain, 120)
  }

  private val lookAgain = Runnable {
    val connection = currentInputConnection ?: return@Runnable
    val selected = !connection.getSelectedText(0).isNullOrEmpty()
    if (writing) connection.finishComposingText()
    val after = connection.getTextAfterCursor(1, 0)?.toString() ?: ""
    perform(Typing.moved(before(), after, resume = !selected && cursor >= 0))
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

  /** What the app wants enter to do, or nothing for a new line. */
  private fun enterAction(): Int? {
    val action = options and EditorInfo.IME_MASK_ACTION
    val newline = options and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0 ||
      action == EditorInfo.IME_ACTION_NONE || action == EditorInfo.IME_ACTION_UNSPECIFIED
    return action.takeUnless { newline }
  }

  private fun pressEnter() {
    val action = enterAction()
    if (action == null) {
      sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
    } else {
      currentInputConnection?.performEditorAction(action)
    }
  }

  // Tools

  override fun onEmoji() = showEmoji(true)

  private fun showEmoji(show: Boolean) {
    val root = root ?: return
    val keys = keys ?: return
    emoji?.let(root::removeView)
    emoji = null
    keys.visibility = if (show) View.GONE else View.VISIBLE
    if (!show) return
    val height = keys.height.takeIf { it > 0 } ?: dp(212)
    emoji = EmojiView(
      this, look, remember = !isPrivate(),
      onType = { onType(it, -1f, -1f) },
      onDelete = { onKey(Typing.Does.DELETE) },
      onBack = { showEmoji(false) },
    ).also { root.addView(it, LinearLayout.LayoutParams(-1, height)) }
  }

  /** Whether there is a text to paste, without looking at it. */
  private fun clip(): ClipDescription? {
    val clipboard = getSystemService(ClipboardManager::class.java)
    return clipboard.primaryClipDescription?.takeIf {
      it.hasMimeType("text/*") &&
        System.currentTimeMillis() - it.timestamp < CLIP_IS_NEW
    }
  }

  override fun onPaste() {
    val clip = getSystemService(ClipboardManager::class.java).primaryClip ?: return
    val text = clip.getItemAt(0)?.coerceToText(this)?.toString()
    if (text.isNullOrEmpty()) return
    perform(Typing.finish())
    currentInputConnection?.commitText(text, 1)
  }

  override fun onSettings() = openApp(MainActivity.EXTRA_KEYBOARD)
  override fun onSwitch() = switchKeyboard()

  private fun switchKeyboard() {
    val switched = Build.VERSION.SDK_INT >= 28 && switchToPreviousInputMethod()
    if (!switched) showPicker()
  }

  private fun showPicker() =
    getSystemService(InputMethodManager::class.java).showInputMethodPicker()

  private fun openApp(page: String) {
    startActivity(
      Intent(this, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        .putExtra(page, true),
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
    /** How much text before the cursor Rust gets to see. */
    private const val AROUND = 64
    /** After that, it's not offered any more. */
    private const val CLIP_IS_NEW = 5 * 60 * 1000L

    /** Whether this keyboard is the one up. The bubble stays away while it is. */
    @Volatile var onScreen = false
      private set
    var onScreenChanged: (() -> Unit)? = null
  }
}
