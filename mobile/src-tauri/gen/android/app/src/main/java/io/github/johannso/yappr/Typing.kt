package io.github.johannso.yappr

import android.content.Context
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject

/**
 * The way to the keyboard's part of Rust, which decides what a key does, what
 * is suggested and what is learned (`crates/yappr-phone/src/typing`). None of it
 * waits for anything, and any thread may call it. `before` is the text before the
 * cursor, or null if the field didn't answer.
 */
object Typing {
  /** The numbers are the same in `android.rs`. */
  enum class Press { TYPE, SPACE, ENTER, DELETE, SHIFT }
  enum class Does { TYPE, SHIFT, DELETE, LETTERS, SYMBOLS, MORE_SYMBOLS, GLOBE, SPACE, ENTER }
  enum class Shift { OFF, ONCE, LOCK }
  enum class Kind { WORD, TYPED, CORRECTION, SHORTCUT, EMOJI }

  /** [x] and [width] are in columns. */
  class Key(
    val does: Does,
    private val text: String,
    private val upper: String,
    private val hold: List<String>,
    private val holdUpper: List<String>,
    val x: Float,
    val width: Float,
  ) {
    fun label(shift: Shift) = if (shift == Shift.OFF) text else upper
    fun hold(shift: Shift) = if (shift == Shift.OFF) hold else holdUpper
    /** What is typed. Rust makes the capitals. */
    fun types() = text
  }

  /** [letters] is the row the letters begin in, or -1. */
  class Keys(val columns: Float, val rows: List<List<Key>>, val letters: Int)
  class Field(val kind: String, val suggest: Boolean, val learn: Boolean)
  class Edit(val what: String, val text: String, val count: Int, val after: Int)
  class Now(val edits: List<Edit>, val shift: Shift, val writing: Boolean, val number: Long)
  class Clip(val text: String, val pinned: Boolean)
  class Suggestion(val text: String, val kind: Kind)
  class Suggestions(val words: List<Suggestion>, val number: Long)

  private val main = Handler(Looper.getMainLooper())
  private val worker by lazy {
    Handler(HandlerThread("yappr-words").apply { start() }.looper)
  }

  private inline fun <reified T : Enum<T>> named(name: String) =
    enumValueOf<T>(name.uppercase().replace('-', '_'))

  private fun <T> JSONArray.each(make: (Int) -> T) = (0 until length()).map(make)
  private fun JSONObject.strings(name: String) = getJSONArray(name).let { all ->
    all.each { all.getString(it) }
  }

  private fun now(json: String?): Now? {
    val now = JSONObject(json ?: return null)
    val edits = now.getJSONArray("edits")
    return Now(
      edits.each {
        val edit = edits.getJSONObject(it)
        Edit(
          edit.getString("do"), edit.optString("text"),
          edit.optInt("count"), edit.optInt("after"),
        )
      },
      named(now.getString("shift")),
      now.getBoolean("writing"),
      now.getLong("number"),
    )
  }

  /** What this phone speaks is what the keyboard begins with. */
  fun speak(context: Context) {
    val locales = context.resources.configuration.locales
    nativeSpeak((0 until locales.size()).joinToString(",") { locales[it].toLanguageTag() })
  }

  /** One language, or all of them if there is no [code]. */
  class Choice(val code: String, val name: String, val keys: String, val chosen: Boolean)

  /** What the globe offers. */
  fun choices(): List<Choice> {
    val choices = JSONArray(nativeChoices() ?: return emptyList())
    return choices.each {
      val choice = choices.getJSONObject(it)
      Choice(
        choice.getString("code"), choice.getString("name"), choice.getString("keys"),
        choice.getBoolean("chosen"),
      )
    }
  }

  /** It's saved, so the answer comes later, as a change of [Phone.keyboard]. */
  fun choose(choice: Choice) {
    worker.post { nativeChoose(choice.code) }
  }

  /** Narrow keys for one thumb. The answer comes like that of [choose]. */
  fun oneHanded(on: Boolean, left: Boolean) {
    worker.post { nativeOneHanded(on, left) }
  }

  fun field(input: Int, options: Int): Field {
    val field = JSONObject(nativeField(input, options) ?: "{}")
    return Field(
      field.optString("kind"), field.optBoolean("suggest"), field.optBoolean("learn"),
    )
  }

  fun keys(input: Int, options: Int, page: Int): Keys? {
    val keys = JSONObject(nativeKeys(input, options, page) ?: return null)
    val rows = keys.getJSONArray("rows")
    return Keys(
      keys.getDouble("columns").toFloat(),
      rows.each { number ->
        val row = rows.getJSONArray(number)
        row.each {
          val key = row.getJSONObject(it)
          Key(
            named(key.getString("does")), key.getString("text"), key.getString("upper"),
            key.strings("hold"), key.strings("hold_upper"),
            key.getDouble("x").toFloat(), key.getDouble("width").toFloat(),
          )
        }
      },
      keys.optInt("letters", -1),
    )
  }

  /** The language of the last text in this [app] is the likeliest. */
  fun begin(input: Int, options: Int, app: String, before: String) =
    now(nativeBegin(input, options, app, before))

  /** [x] and [y] are in columns and rows of the letters, or below 0. */
  fun press(press: Press, text: String, x: Float, y: Float, before: String?) =
    now(nativePress(press.ordinal, text, x, y, before, SystemClock.uptimeMillis()))

  fun pick(word: String, before: String?) = now(nativePick(word, before))
  fun glide(path: FloatArray, before: String?) = now(nativeGlide(path, before))
  /** A word may be [selected]. */
  fun moved(before: String, selected: String, after: String, resume: Boolean) =
    now(nativeMoved(before, selected, after, resume))
  /** A text that was spoken. */
  fun insert(text: String) = now(nativeInsert(text))
  fun finish() = now(nativeFinish())

  /** How many characters to delete for one word before the cursor, for two … */
  fun wordsBack(before: String): List<Int> {
    val all = JSONArray(nativeWordsBack(before) ?: "[]")
    return all.each { all.getInt(it) }
  }

  fun neverSuggest(word: String) = now(nativeNeverSuggest(word))

  /** Adds a word, here and on the computers. */
  fun teach(word: String) {
    worker.post { nativeTeach(word) }
  }

  /** Looks for words on another thread. The first time it reads the list, too. */
  fun suggest(context: Context, done: (Suggestions) -> Unit) {
    val app = context.applicationContext
    worker.removeCallbacksAndMessages(LOOKING)
    fun look() {
      // One list after the other, so that the first words don't wait for all.
      nativeNeeds(false)?.let { read(app, it) }
      val found = JSONObject(nativeSuggestions() ?: return)
      val words = found.getJSONArray("words")
      val suggestions = Suggestions(
        words.each {
          val word = words.getJSONObject(it)
          Suggestion(word.getString("text"), named(word.getString("kind")))
        },
        found.getLong("number"),
      )
      main.post { done(suggestions) }
      if (nativeNeeds(false) != null) {
        worker.postAtTime(::look, LOOKING, SystemClock.uptimeMillis())
      }
    }
    worker.postAtTime(::look, LOOKING, SystemClock.uptimeMillis())
  }

  /** Someone copied this. False if it isn't kept. */
  fun copied(text: String, time: Long) = nativeCopied(text, time)

  /** What was copied lately, and what someone pinned. */
  fun clips(): List<Clip> {
    val all = JSONArray(nativeClips(System.currentTimeMillis()) ?: "[]")
    return all.each {
      val clip = all.getJSONObject(it)
      Clip(clip.getString("text"), clip.getBoolean("pinned"))
    }
  }

  fun pin(clip: Clip, on: Boolean, done: () -> Unit) {
    worker.post {
      nativePinClip(clip.text, on, System.currentTimeMillis())
      main.post(done)
    }
  }

  fun delete(clip: Clip, done: () -> Unit) {
    worker.post {
      nativeDeleteClip(clip.text)
      main.post(done)
    }
  }

  private fun read(app: Context, file: String) =
    nativeRead(file, app.assets.open(file).use { it.readBytes() })

  /** Looks for emoji in all languages. Only the last question gets an answer. */
  fun searchEmoji(context: Context, query: String, done: (List<String>) -> Unit) {
    val app = context.applicationContext
    worker.removeCallbacksAndMessages(SEARCHING)
    val look = Runnable {
      while (true) read(app, nativeNeeds(true) ?: break)
      val found = JSONArray(nativeSearchEmoji(query) ?: "[]")
      val signs = found.each { found.getString(it) }
      main.post { done(signs) }
    }
    worker.postAtTime(look, SEARCHING, SystemClock.uptimeMillis())
  }

  /** Writes down what was learned. */
  fun save() {
    worker.post { nativeSave() }
  }

  private val LOOKING = Any()
  private val SEARCHING = Any()

  @JvmStatic private external fun nativeSpeak(languages: String)
  @JvmStatic private external fun nativeChoices(): String?
  @JvmStatic private external fun nativeChoose(code: String)
  @JvmStatic private external fun nativeOneHanded(on: Boolean, left: Boolean)
  @JvmStatic private external fun nativeField(input: Int, options: Int): String?
  @JvmStatic private external fun nativeKeys(input: Int, options: Int, page: Int): String?
  @JvmStatic private external fun nativeBegin(
    input: Int, options: Int, app: String, before: String,
  ): String?
  @JvmStatic private external fun nativeNeeds(emoji: Boolean): String?
  @JvmStatic private external fun nativeRead(file: String, list: ByteArray)
  @JvmStatic private external fun nativeSearchEmoji(query: String): String?
  @JvmStatic private external fun nativePress(
    what: Int, key: String, x: Float, y: Float, before: String?, time: Long,
  ): String?
  @JvmStatic private external fun nativePick(word: String, before: String?): String?
  @JvmStatic private external fun nativeGlide(path: FloatArray, before: String?): String?
  @JvmStatic private external fun nativeMoved(
    before: String, selected: String, after: String, resume: Boolean,
  ): String?
  @JvmStatic private external fun nativeInsert(text: String): String?
  @JvmStatic private external fun nativeFinish(): String?
  @JvmStatic private external fun nativeSuggestions(): String?
  @JvmStatic private external fun nativeWordsBack(before: String): String?
  @JvmStatic private external fun nativeNeverSuggest(word: String): String?
  @JvmStatic private external fun nativeTeach(word: String)
  @JvmStatic private external fun nativeCopied(copied: String, now: Long): Boolean
  @JvmStatic private external fun nativeClips(now: Long): String?
  @JvmStatic private external fun nativePinClip(clip: String, on: Boolean, now: Long)
  @JvmStatic private external fun nativeDeleteClip(clip: String)
  @JvmStatic private external fun nativeSave()
}
