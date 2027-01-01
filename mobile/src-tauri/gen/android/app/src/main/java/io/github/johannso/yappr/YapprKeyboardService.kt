package io.github.johannso.yappr

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.drawable.RippleDrawable
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InlineSuggestionsRequest
import android.view.inputmethod.InlineSuggestionsResponse
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.Toast
import androidx.annotation.RequiresApi
import androidx.core.view.WindowCompat
import kotlin.math.roundToInt

/**
 * The Yappr keyboard: keys, words above them, and a button to talk. This
 * connects them with the text field. What a key does is decided in Rust, see
 * [Typing], and what becomes of a dictation too, see [Dictation].
 */
class YapprKeyboardService : InputMethodService(), KeysView.Listener, BarView.Listener {
  private val main = Handler(Looper.getMainLooper())
  /**
   * Whoever asks a text field for its text waits for the app it's in. That may
   * be slow, and in Yappr itself it would wait for the thread that is waiting.
   * So all of that happens here, one key after another.
   */
  private val asking = HandlerThread("yappr-typing").apply { start() }
  private val asker = Handler(asking.looper)
  /** Held from what Rust says until it's done. Nobody waits for an app with it. */
  private val one = Any()
  private lateinit var dictation: Dictation
  /** A line that is shown for a moment instead of the usual one. */
  private var notice: String? = null
  private val clearNotice = Runnable { notice = null; render() }

  /** Everything, with room beside the [root] when one hand types. */
  private var frame: LinearLayout? = null
  private var root: LinearLayout? = null
  private var bar: BarView? = null
  private var keys: KeysView? = null
  private var emoji: EmojiView? = null
  private var languages: LanguagePopup? = null
  private val emojis by lazy { Emojis(this) }
  /** While it's there, the keys write into it. */
  private var search: EmojiSearch? = null
  private var clips: ClipsView? = null
  private var look = Theme.dark

  /** The text field, as its app describes it. */
  private var input = 0
  private var options = 0
  private var field = Typing.Field("text", suggest = false, learn = false)
  /** 0 for letters, then the two with symbols. */
  private var page = 0
  /** [Phone.keyboard] when the keys were made. */
  private var settings = ""
  @Volatile private var writing = false
  @Volatile private var number = 0L
  /** Where the cursor is, or -1. */
  @Volatile private var cursor = -1
  @Volatile private var selected = false

  override fun onCreate() {
    super.onCreate()
    dictation = Dictation(this, Phone.Place.KEYBOARD, ::render, ::say, ::type)
    Phone.open(this)
    // Also while other apps are in front, for those who want to find it again.
    getSystemService(ClipboardManager::class.java).addPrimaryClipChangedListener(copied)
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
    val frame = LinearLayout(this).apply {
      setBackgroundColor(look.panel)
      clipChildren = false
      clipToPadding = false
    }
    // Room for the gesture bar where the keyboard is drawn behind it.
    frame.setOnApplyWindowInsetsListener { view, insets ->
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
    search = null
    clips = null
    this.root = root
    this.frame = frame
    window.window?.let {
      // Android's own buttons are drawn on the panel, too.
      WindowCompat.getInsetsController(it, it.decorView).isAppearanceLightNavigationBars =
        look === Theme.light
    }
    bar?.fill(autofill)
    showKeys()
    render()
    return frame
  }

  private fun isLandscape() =
    resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE

  /** Puts the keys where a thumb reaches them, or lets them fill the screen. */
  private fun arrange() {
    val frame = frame ?: return
    val root = root ?: return
    val narrow = Feel.oneHanded && !isLandscape()
    val wanted = if (!narrow) "whole" else if (Feel.left) "left" else "right"
    if (frame.tag == wanted) return
    frame.tag = wanted
    frame.removeAllViews()
    frame.addView(root, LinearLayout.LayoutParams(0, -2, if (narrow) 0.82f else 1f))
    if (narrow) {
      val side = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER
      }
      val other = if (Feel.left) R.drawable.ic_keyboard_right else R.drawable.ic_keyboard_left
      side.addView(sideButton(other, R.string.keyboard_other_hand) {
        Typing.oneHanded(true, left = !Feel.left)
      })
      side.addView(sideButton(R.drawable.ic_keyboard_whole, R.string.keyboard_whole) {
        Typing.oneHanded(false, Feel.left)
      })
      frame.addView(
        side, if (Feel.left) 1 else 0, LinearLayout.LayoutParams(0, -1, 0.18f),
      )
    }
  }

  private fun sideButton(icon: Int, label: Int, onTap: () -> Unit) = ImageButton(this).apply {
    setImageResource(icon)
    imageTintList = ColorStateList.valueOf(look.ink2)
    background = RippleDrawable(ColorStateList.valueOf(look.selected), null, null)
    contentDescription = getString(label)
    layoutParams = LinearLayout.LayoutParams(-1, dp(64))
    setOnClickListener {
      Feel.tap(it)
      onTap()
    }
  }

  /** The keys for this field, page and language. */
  private fun showKeys() {
    settings = Phone.keyboard
    Feel.read(settings)
    arrange()
    keys?.apply {
      tools = KeysView.Tool.entries.filter {
        when (it) {
          KeysView.Tool.ONE_HAND -> !isLandscape()
          KeysView.Tool.CLIPS -> Feel.clipboard
          else -> true
        }
      }
      keys = Typing.keys(input, options, page)
      glides = field.suggest && search == null
      previews = !isPassword()
      enter = if (search == null) enterIcon() else R.drawable.ic_keyboard_check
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
      canPaste = clip() != null || Feel.clipboard,
    )
  }

  /** The language or another setting changed. */
  private fun reload() {
    showKeys()
    begin(input, options)
  }

  /** Tells Rust about the field. */
  private fun begin(input: Int, options: Int) = decide { connection, before ->
    // A word from before isn't ours any more.
    connection.finishComposingText()
    Typing.begin(input, options, currentInputEditorInfo?.packageName ?: "", before ?: "")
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
    // Views that were made while it was hidden don't know about the gesture bar.
    // They would jump up with the first key.
    frame?.requestApplyInsets()
    keep()
    setOnScreen(true)
    dictation.open()
    render()
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    asker.removeCallbacks(lookAgain)
    input = info?.inputType ?: 0
    options = info?.imeOptions ?: 0
    field = Typing.field(input, options)
    cursor = info?.initialSelEnd ?: -1
    selected = info != null && info.initialSelStart != info.initialSelEnd
    // Some apps start over while someone types.
    if (!restarting) {
      page = 0
      showEmoji(false)
    }
    showKeys()
    begin(input, options)
    render()
  }

  override fun onFinishInputView(finishing: Boolean) {
    languages?.dismiss()
    asker.removeCallbacks(lookAgain)
    // Android's own way would finish the word here and now, before the last keys
    // have reached the field, and they would write it once more.
    decide(asks = false) { _, _ -> Typing.finish() }
    Typing.save()
  }

  // Password managers

  private var autofill: List<View> = emptyList()
  /** Those for an earlier field may still be on their way. */
  private var fills = 0

  @RequiresApi(Build.VERSION_CODES.R)
  override fun onCreateInlineSuggestionsRequest(more: Bundle): InlineSuggestionsRequest =
    Autofill.request(this, Theme.of(this))

  @RequiresApi(Build.VERSION_CODES.R)
  override fun onInlineSuggestionsResponse(response: InlineSuggestionsResponse): Boolean {
    val turn = ++fills
    Autofill.show(this, response) { if (turn == fills) fill(it) }
    return true
  }

  private fun fill(views: List<View>) {
    autofill = views
    bar?.fill(views)
  }

  override fun onFinishInput() {
    super.onFinishInput()
    fills += 1
    fill(emptyList())
  }

  override fun onWindowHidden() {
    super.onWindowHidden()
    setOnScreen(false)
    notice = null
    dictation.close()
  }

  override fun onDestroy() {
    getSystemService(ClipboardManager::class.java).removePrimaryClipChangedListener(copied)
    main.removeCallbacksAndMessages(null)
    asking.quitSafely()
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
        Feel.tap(view)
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

  /**
   * Why there may be no text soon, or it may have more mistakes. The recording
   * is kept.
   */
  private fun problem(): String? {
    val name = Phone.computer ?: getString(R.string.your_computer)
    return when (Phone.link) {
      "phone-too-old" -> getString(R.string.phone_too_old)
      "computer-too-old" -> getString(R.string.computer_too_old, name)
      "off" -> getString(R.string.computer_off, name)
      // Who has no computer knows that it's always the phone.
      "phone" -> Phone.computer?.let { getString(R.string.phone_alone, it) }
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
    val connection = currentInputConnection ?: return false
    // A word that is being typed stays as it is, and the text comes after it.
    return synchronized(one) { perform(connection, Typing.insert(text)) }
  }

  // Typing

  /** Lets Rust decide with the text before the cursor, and does what it says. */
  private fun decide(
    asks: Boolean = true,
    then: ((InputConnection) -> Unit)? = null,
    ask: (InputConnection, String?) -> Typing.Now?,
  ) {
    // The field that is there now, even if it's another one's turn soon.
    val connection = currentInputConnection ?: return
    asker.post {
      val before = if (asks) connection.getTextBeforeCursor(AROUND, 0)?.toString() else null
      synchronized(one) { perform(connection, ask(connection, before)) }
      then?.invoke(connection)
    }
  }

  /** Does what Rust says, and looks for words that fit. False if it can't. */
  private fun perform(connection: InputConnection, now: Typing.Now?): Boolean {
    now ?: return false
    var done = true
    if (now.edits.isNotEmpty()) {
      // What Android tells about the cursor from now on is about this.
      if (!selected) asker.removeCallbacks(lookAgain)
      connection.beginBatchEdit()
      for (edit in now.edits) {
        done = when (edit.what) {
          "compose" -> connection.setComposingText(edit.text, 1)
          "commit" -> connection.commitText(edit.text, 1)
          "finish" -> connection.finishComposingText()
          "delete" -> connection.deleteSurroundingText(edit.count, edit.after)
          "backspace" -> deleteBackward(connection)
          "resume" -> connection.setComposingRegion(cursor - edit.count, cursor)
          else -> true
        } && done
      }
      connection.endBatchEdit()
    }
    writing = now.writing
    number = now.number
    main.post {
      if (now.number != number) return@post
      keys?.shift = now.shift
      if (!field.suggest) suggested(emptyList())
    }
    if (field.suggest) {
      Typing.suggest(this) { if (it.number == number) suggested(it.words) }
    }
    return done
  }

  /** The time of the clip that someone pasted, or typed on instead. */
  private var passed = 0L

  private fun suggested(found: List<Typing.Suggestion>) {
    val bar = bar ?: return
    // What was just copied is wanted more than a guess at the next word.
    val guesses = !writing && found.none { it.kind == Typing.Kind.TYPED }
    val copied = if (found.isEmpty()) null else clip()?.timestamp
    if (!guesses && copied != null) passed = copied
    val wanted = if (guesses && copied != null && copied != passed) emptyList() else found
    val words = wanted.mapNotNull {
      if (it.kind != Typing.Kind.EMOJI) return@mapNotNull it
      if (!Emojis.canDraw(it.text)) null else Typing.Suggestion(emojis.toned(it.text), it.kind)
    }
    if (words.isEmpty() && bar.suggestions.isEmpty()) return
    bar.answer()
    bar.suggestions = words
    render()
  }

  override fun onType(text: String, x: Float, y: Float) {
    search?.let { return it.type(text) }
    decide { _, before -> Typing.press(Typing.Press.TYPE, text, x, y, before) }
  }

  private fun typeEmoji(sign: String) {
    // Nothing is remembered from a private tab.
    if (!isPrivate()) emojis.used(sign)
    decide { _, before -> Typing.press(Typing.Press.TYPE, sign, -1f, -1f, before) }
  }

  override fun onKey(does: Typing.Does) {
    val search = search
    when (does) {
      Typing.Does.SPACE -> {
        if (search != null) search.type(" ") else press(Typing.Press.SPACE)
        turnTo(0)
      }
      Typing.Does.ENTER -> if (search != null) search.first() else enterAction().let { action ->
        press(Typing.Press.ENTER) { pressEnter(it, action) }
      }
      Typing.Does.DELETE -> if (search != null) search.delete() else press(Typing.Press.DELETE)
      Typing.Does.SHIFT -> press(Typing.Press.SHIFT)
      Typing.Does.LETTERS -> turnTo(0)
      Typing.Does.SYMBOLS -> turnTo(1)
      Typing.Does.MORE_SYMBOLS -> turnTo(2)
      Typing.Does.GLOBE -> chooseLanguage()
      Typing.Does.TYPE -> {}
    }
  }

  private fun press(press: Typing.Press, then: ((InputConnection) -> Unit)? = null) =
    decide(then = then) { _, before -> Typing.press(press, "", -1f, -1f, before) }

  private fun chooseLanguage() {
    val keys = keys ?: return
    languages?.dismiss()
    // The answer comes with the settings, see [render].
    languages = LanguagePopup(this, look, Typing.choices(), Typing::choose).apply { showOver(keys) }
  }

  override fun onHoldGlobe() = showPicker()

  override fun onTool(tool: KeysView.Tool) = when (tool) {
    KeysView.Tool.EMOJI -> showEmoji(true)
    KeysView.Tool.CLIPS -> showClips(true)
    KeysView.Tool.ONE_HAND -> Typing.oneHanded(!Feel.oneHanded, Feel.left)
    KeysView.Tool.SWITCH -> switchKeyboard()
    KeysView.Tool.SETTINGS -> openApp(MainActivity.EXTRA_KEYBOARD)
  }

  override fun onGlide(path: FloatArray, first: String) = decide { _, before ->
    Typing.glide(path, before)?.takeIf { it.edits.isNotEmpty() }
      // It was only a careless tap.
      ?: Typing.press(Typing.Press.TYPE, first, -1f, -1f, before)
  }

  override fun onPick(word: String) = decide { _, before -> Typing.pick(word, before) }

  override fun onPickEmoji(sign: String) {
    if (!isPrivate()) emojis.used(sign)
    onPick(sign)
  }

  override fun onHold(word: String, typed: Boolean) {
    val bar = bar ?: return
    if (typed) {
      bar.ask(getString(R.string.keyboard_add, word), getString(R.string.keyboard_add_yes)) {
        Typing.teach(word)
      }
      return
    }
    val yes = getString(R.string.keyboard_never_yes)
    bar.ask(getString(R.string.keyboard_never, word), yes) {
      decide(asks = false) { _, _ -> Typing.neverSuggest(word) }
      // The file has it at once, even if the keyboard is never closed properly.
      Typing.save()
    }
  }

  /** Where the text ended when a finger slid from delete, and [Typing.wordsBack]. */
  private class Back(val end: Int, val words: List<Int>) {
    var chosen = 0
  }

  /** Belongs to [asker]. */
  private var back: Back? = null

  /** Shows what goes away, so that nobody deletes too much. */
  override fun onSelectWords(count: Int) {
    if (search == null) selectWords(count)
  }

  private fun selectWords(count: Int) = decide(asks = false, then = { connection ->
    val back = back ?: lookBack(connection).also { back = it }
    back.chosen = if (count == 0) 0 else back.words.getOrNull(count - 1) ?: back.words.lastOrNull() ?: 0
    if (back.end >= 0) connection.setSelection(back.end - back.chosen, back.end)
  }) { _, _ -> Typing.finish() }

  private fun lookBack(connection: InputConnection): Back {
    // Android's news about the letter that was just deleted may still be on the way.
    val now = connection.getExtractedText(ExtractedTextRequest(), 0)
    val before = connection.getTextBeforeCursor(MOST_DELETED, 0)?.toString() ?: ""
    return Back(now?.let { it.startOffset + it.selectionEnd } ?: cursor, Typing.wordsBack(before))
  }

  override fun onDeleteSelected() {
    search?.let { return it.clear() }
    deleteSelected()
  }

  private fun deleteSelected() = decide(asks = false, then = { connection ->
    back?.takeIf { it.chosen > 0 }?.let {
      if (it.end >= 0) connection.commitText("", 1)
      else connection.deleteSurroundingText(it.chosen, 0)
    }
    back = null
  }) { _, _ -> null }

  override fun onCursor(by: Int) {
    if (search != null) return
    decide(asks = false, then = { move(it, by) }) { _, _ -> Typing.finish().takeIf { writing } }
  }

  private fun move(connection: InputConnection, by: Int) {
    val next =
      if (by < 0) connection.getTextBeforeCursor(2, 0) else connection.getTextAfterCursor(2, 0)
    if (next.isNullOrEmpty()) return
    if (cursor < 0) {
      key(connection, if (by < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT)
      return
    }
    // Emoji are two of Java's characters, and nobody stops in between.
    val pair = next.length == 2 && Character.isSurrogatePair(next[0], next[1])
    cursor += if (pair) by * 2 else by
    connection.setSelection(cursor, cursor)
  }

  /** The cursor went somewhere, by a finger or by what was just typed. */
  override fun onUpdateSelection(
    oldStart: Int, oldEnd: Int, newStart: Int, newEnd: Int, wordStart: Int, wordEnd: Int,
  ) {
    super.onUpdateSelection(oldStart, oldEnd, newStart, newEnd, wordStart, wordEnd)
    cursor = newEnd
    selected = newStart != newEnd
    asker.removeCallbacks(lookAgain)
    val ours = writing && newStart == newEnd && wordEnd == newEnd
    // News about what was typed before may come late. What isn't corrected soon
    // is true. Typing never selects anything, and the next key is for all of it.
    if (!ours) asker.postDelayed(lookAgain, if (selected) 0 else 120)
  }

  private val lookAgain = Runnable {
    val connection = currentInputConnection ?: return@Runnable
    val before = connection.getTextBeforeCursor(AROUND, 0)?.toString() ?: return@Runnable
    val after = connection.getTextAfterCursor(AROUND, 0)?.toString() ?: ""
    // Only a word is of interest, not a whole text.
    val marked = if (selected) connection.getSelectedText(0)?.take(AROUND)?.toString() else null
    synchronized(one) {
      if (writing) connection.finishComposingText()
      perform(connection, Typing.moved(before, marked ?: "", after, resume = !selected && cursor >= 0))
    }
  }

  private fun deleteBackward(connection: InputConnection) =
    if (selected) {
      connection.commitText("", 1)
    } else {
      // A key press, so the app deletes what it considers one character.
      key(connection, KeyEvent.KEYCODE_DEL)
    }

  private fun key(connection: InputConnection, code: Int): Boolean {
    val time = SystemClock.uptimeMillis()
    val flags = KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE
    return listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).all { action ->
      connection.sendKeyEvent(
        KeyEvent(
          time, SystemClock.uptimeMillis(), action, code, 0, 0,
          KeyCharacterMap.VIRTUAL_KEYBOARD, 0, flags,
        ),
      )
    }
  }

  /** What the app wants enter to do, or nothing for a new line. */
  private fun enterAction(): Int? {
    val action = options and EditorInfo.IME_MASK_ACTION
    val newline = options and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0 ||
      action == EditorInfo.IME_ACTION_NONE || action == EditorInfo.IME_ACTION_UNSPECIFIED
    return action.takeUnless { newline }
  }

  private fun pressEnter(connection: InputConnection, action: Int?) {
    if (action == null) {
      key(connection, KeyEvent.KEYCODE_ENTER)
    } else {
      connection.performEditorAction(action)
    }
  }

  // Tools

  /** Instead of the bar, since both would take too much of the screen. */
  private fun showSearch(show: Boolean) {
    val root = root ?: return
    if (!show && search == null) return
    if (show) showEmoji(false)
    search?.let(root::removeView)
    search = if (!show) null else EmojiSearch(
      this, look, emojis,
      onFind = { query, found -> Typing.searchEmoji(this, query, found) },
      onType = ::typeEmoji,
      onClose = { showSearch(false) },
    ).also { root.addView(it, 0, LinearLayout.LayoutParams(-1, -2)) }
    bar?.visibility = if (show) View.GONE else View.VISIBLE
    page = 0
    showKeys()
  }

  private fun showEmoji(show: Boolean) {
    val root = root ?: return
    val keys = keys ?: return
    showSearch(false)
    showClips(false)
    emoji?.let(root::removeView)
    emoji = null
    keys.visibility = if (show) View.GONE else View.VISIBLE
    if (!show) return
    emoji = EmojiView(
      this, look, emojis,
      onType = ::typeEmoji,
      onDelete = { onKey(Typing.Does.DELETE) },
      onSearch = { showSearch(true) },
      onBack = { showEmoji(false) },
    ).also { root.addView(it, LinearLayout.LayoutParams(-1, keysHeight(keys))) }
  }

  /** Someone copied something, so there may be a button to paste it now. */
  private val copied = ClipboardManager.OnPrimaryClipChangedListener {
    keep()
    render()
  }

  /** The time of the last clip that was looked at. */
  private var kept = 0L
  /** It wasn't one to keep. */
  private var hidden = false

  /** Keeps what was copied, if someone wants that. Otherwise nobody reads it. */
  private fun keep() {
    Feel.read(Phone.keyboard)
    val about = clip() ?: return
    if (!Feel.clipboard || about.timestamp == kept) return
    kept = about.timestamp
    val sensitive = about.extras?.getBoolean(
      if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE
      else "android.content.extra.IS_SENSITIVE",
    ) == true
    // Nor what is copied in a private tab.
    hidden = sensitive || onScreen && isPrivate() ||
      !(copiedText()?.let { Typing.copied(it, about.timestamp) } ?: false)
  }

  private fun copiedText() = getSystemService(ClipboardManager::class.java)
    .primaryClip?.getItemAt(0)?.coerceToText(this)?.toString()

  private fun showClips(show: Boolean) {
    val root = root ?: return
    val keys = keys ?: return
    if (!show && clips == null) return
    if (show) showEmoji(false)
    clips?.let(root::removeView)
    clips = null
    keys.visibility = if (show) View.GONE else View.VISIBLE
    if (!show) return
    keep()
    clips = ClipsView(
      this, look,
      hidden = { hidden && clip() != null },
      onPaste = ::paste,
      onPasteHidden = { copiedText()?.let(::paste) },
      onDelete = ::forgetCopied,
      onBack = { showClips(false) },
    ).also { root.addView(it, LinearLayout.LayoutParams(-1, keysHeight(keys))) }
  }

  /** Whoever deletes it here doesn't want to find it on the clipboard. */
  private fun forgetCopied(clip: Typing.Clip) {
    if (Build.VERSION.SDK_INT >= 28 && copiedText() == clip.text) {
      getSystemService(ClipboardManager::class.java).clearPrimaryClip()
    }
  }

  private fun keysHeight(keys: View) = keys.height.takeIf { it > 0 } ?: dp(212)

  /** Whether there is a text to paste, without looking at it. */
  private fun clip(): ClipDescription? {
    val clipboard = getSystemService(ClipboardManager::class.java)
    return clipboard.primaryClipDescription?.takeIf {
      it.hasMimeType("text/*") &&
        System.currentTimeMillis() - it.timestamp < CLIP_IS_NEW
    }
  }

  override fun onPaste() {
    passed = clip()?.timestamp ?: passed
    if (Feel.clipboard) showClips(true) else copiedText()?.let(::paste)
  }

  private fun paste(text: String) {
    if (text.isEmpty()) return
    decide(asks = false, then = { it.commitText(text, 1) }) { _, _ -> Typing.finish() }
  }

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
    /** How much text on each side of the cursor Rust gets to see. It tells the language. */
    private const val AROUND = 256
    /** So much can go away in one slide. */
    private const val MOST_DELETED = 1000
    /** After that, it's not offered any more. */
    private const val CLIP_IS_NEW = 5 * 60 * 1000L

    /** Whether this keyboard is the one up. The bubble stays away while it is. */
    @Volatile var onScreen = false
      private set
    var onScreenChanged: (() -> Unit)? = null
  }
}
