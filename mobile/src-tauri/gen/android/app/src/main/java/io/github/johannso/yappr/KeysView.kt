package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.customview.widget.ExploreByTouchHelper
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * All the keys in one view, so that several fingers can type and one can glide
 * from key to key. It says what was pressed and knows nothing of text.
 */
@SuppressLint("ViewConstructor")
class KeysView(context: Context, private val look: Theme, private val on: Listener) :
  View(context) {
  interface Listener {
    /** The place is in columns and rows of the letters, or below 0. */
    fun onType(text: String, x: Float, y: Float)
    fun onKey(does: Typing.Does)
    fun onHoldGlobe()
    /** Chosen from what holding enter shows. */
    fun onTool(tool: Tool)
    /** Places in turns, as in [onType]. */
    fun onGlide(path: FloatArray, first: String)
    /** A finger on space moves the cursor, by one or minus one. */
    fun onCursor(by: Int)
    /** A finger slid from delete to the left, over so many words. */
    fun onSelectWords(count: Int)
    /** It let go there. */
    fun onDeleteSelected()
  }

  /** What enter offers when it's held, the likeliest first. */
  enum class Tool(val icon: Int, val label: Int) {
    EMOJI(R.drawable.ic_keyboard_emoji, R.string.keyboard_emoji),
    CLIPS(R.drawable.ic_keyboard_paste, R.string.keyboard_clips),
    ONE_HAND(R.drawable.ic_keyboard_hand, R.string.keyboard_one_hand),
    SWITCH(R.drawable.ic_keyboard_keyboard, R.string.keyboard_switch),
    SETTINGS(R.drawable.ic_keyboard_settings, R.string.keyboard_settings),
  }

  /** One of those that are shown above a held key: an accent or a tool. */
  private class Choice(val text: String, val tool: Tool? = null)

  private class Finger(var key: Typing.Key, val row: Int, val x: Float, val y: Float) {
    /** What is shown above the key while it's held, and which one is meant. */
    var hold: List<Choice> = emptyList()
    var chosen = 0
    var holdLeft = 0f
    var gliding = false
    /** On space, where the cursor last moved. */
    var slid: Float? = null
    /** On delete, over how many words it slid. */
    var words: Int? = null
    val path = ArrayList<Float>()
  }

  var keys: Typing.Keys? = null
    set(value) {
      field = value
      release()
      touch.invalidateRoot()
      requestLayout()
      invalidate()
    }
  var shift = Typing.Shift.OFF
    set(value) {
      if (field == value) return
      field = value
      invalidate()
    }
  /** What enter does in this field. */
  var enter = R.drawable.ic_keyboard_enter
    set(value) { field = value; invalidate() }
  var glides = false
  /** Those of [Tool] that make sense now. */
  var tools = Tool.entries.toList()

  private val main = Handler(Looper.getMainLooper())
  private val density = resources.displayMetrics.density
  private val fingers = LinkedHashMap<Int, Finger>()
  private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
  private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
  private val trail = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.STROKE
    strokeWidth = dp(5)
    strokeCap = Paint.Cap.ROUND
    strokeJoin = Paint.Join.ROUND
    color = look.accentInk
    alpha = 150
  }
  private val box = RectF()
  private val line = Path()
  private val touch = Touch()

  init {
    ViewCompat.setAccessibilityDelegate(this, touch)
  }

  private fun dp(value: Int) = value * density

  /** One row, by how much room the screen has. */
  private fun rowHeight() =
    if (resources.configuration.screenHeightDp < 480) dp(40) else dp(53) * Feel.height

  override fun onMeasure(width: Int, height: Int) {
    val rows = keys?.rows?.size ?: 4
    // Five rows are a little lower, or they'd hide too much.
    val row = rowHeight() * if (rows > 4) 0.9f else 1f
    setMeasuredDimension(MeasureSpec.getSize(width), (rows * row).roundToInt())
  }

  private fun columnWidth() = width / (keys?.columns ?: 10f)
  private fun row() = height / (keys?.rows?.size ?: 4).toFloat()

  /** The whole place a key takes, with the gaps around it. */
  private fun place(key: Typing.Key, row: Int, into: RectF) {
    val column = columnWidth()
    into.set(key.x * column, row * row(), (key.x + key.width) * column, (row + 1) * row())
  }

  /** Where the globe is in this view, if there is one. */
  fun globe(): Rect? {
    keys?.rows?.forEachIndexed { number, row ->
      val globe = row.find { it.does == Typing.Does.GLOBE } ?: return@forEachIndexed
      place(globe, number, box)
      return Rect().also(box::round)
    }
    return null
  }

  // Drawing

  override fun onDraw(canvas: Canvas) {
    val keys = keys ?: return
    keys.rows.forEachIndexed { number, row -> row.forEach { draw(canvas, it, number) } }
    fingers.values.forEach { finger ->
      when {
        finger.gliding -> drawTrail(canvas, finger)
        finger.hold.isNotEmpty() -> drawHold(canvas, finger)
        finger.key.does == Typing.Does.TYPE -> drawPreview(canvas, finger)
      }
    }
  }

  private fun draw(canvas: Canvas, key: Typing.Key, row: Int) {
    val pressed = fingers.values.any { it.key === key && !it.gliding }
    place(key, row, box)
    box.inset(dp(3).coerceAtMost(box.width() * 0.08f), dp(4))
    val letter = key.does == Typing.Does.TYPE || key.does == Typing.Does.SPACE
    fill.color = when {
      key.does == Typing.Does.ENTER -> look.accent
      key.does == Typing.Does.SHIFT && shift != Typing.Shift.OFF -> look.ink
      letter -> look.raised
      else -> look.field
    }
    val corner = dp(11)
    canvas.drawRoundRect(box, corner, corner, fill)
    if (pressed) {
      fill.color = look.selected
      canvas.drawRoundRect(box, corner, corner, fill)
    }
    val icon = when (key.does) {
      Typing.Does.SHIFT ->
        if (shift == Typing.Shift.LOCK) R.drawable.ic_keyboard_shift_lock
        else R.drawable.ic_keyboard_shift
      Typing.Does.DELETE -> R.drawable.ic_keyboard_backspace
      Typing.Does.GLOBE -> R.drawable.ic_keyboard_globe
      Typing.Does.ENTER -> enter
      else -> 0
    }
    if (icon != 0) {
      val color = when {
        key.does == Typing.Does.ENTER -> look.onAccent
        key.does == Typing.Does.SHIFT && shift != Typing.Shift.OFF -> look.panel
        else -> look.ink2
      }
      drawIcon(canvas, icon, color)
      return
    }
    text.typeface = Fonts.text(context)
    when (key.does) {
      Typing.Does.SPACE -> {
        text.textSize = dp(14)
        text.color = look.ink3
        // Two languages may be too long for it.
        val room = (box.width() - dp(12)) / text.measureText(label(key))
        if (room < 1) text.textSize *= room
        write(canvas, label(key), box.centerX(), box.centerY())
      }
      Typing.Does.TYPE -> {
        text.textSize = if (label(key).length > 1) dp(16) else dp(22)
        text.color = look.ink
        write(canvas, label(key), box.centerX(), box.centerY())
        key.hold(shift).firstOrNull()?.takeIf { it[0].isDigit() }?.let {
          text.textSize = dp(10)
          text.color = look.ink3
          write(canvas, it, box.right - dp(7), box.top + dp(9))
        }
      }
      else -> {
        text.textSize = dp(15)
        text.color = look.ink2
        write(canvas, label(key), box.centerX(), box.centerY())
      }
    }
  }

  private fun label(key: Typing.Key) = key.label(shift).ifEmpty {
    if (key.does == Typing.Does.SPACE) context.getString(R.string.keyboard_space) else ""
  }

  private fun write(canvas: Canvas, what: String, x: Float, y: Float) =
    canvas.drawText(what, x, y - (text.ascent() + text.descent()) / 2, text)

  private val icons = HashMap<Int, Drawable?>()

  private fun drawIcon(canvas: Canvas, icon: Int, color: Int) {
    val drawable = icons.getOrPut(icon) { context.getDrawable(icon)?.mutate() } ?: return
    val half = dp(11).roundToInt()
    val x = box.centerX().roundToInt()
    val y = box.centerY().roundToInt()
    drawable.setTint(color)
    drawable.setBounds(x - half, y - half, x + half, y + half)
    drawable.draw(canvas)
  }

  /**
   * Where something above a key begins. Over the first row there is only the
   * bar, and what is higher would be cut off.
   */
  private fun above(key: RectF, height: Float) =
    maxOf(key.top - height - dp(2), dp(2) - top)

  /** The letter above the finger that hides it. Not where others may look. */
  private fun drawPreview(canvas: Canvas, finger: Finger) {
    if (!previews) return
    place(finger.key, finger.row, box)
    val width = maxOf(box.width(), dp(44))
    val middle = box.centerX().coerceIn(width / 2, this.width - width / 2)
    val top = above(box, dp(48))
    box.set(middle - width / 2, top, middle + width / 2, top + dp(48))
    fill.color = look.float
    canvas.drawRoundRect(box, dp(14), dp(14), fill)
    text.typeface = Fonts.text(context)
    text.textSize = dp(26)
    text.color = look.ink
    write(canvas, label(finger.key), box.centerX(), box.centerY())
  }

  /** False for passwords. */
  var previews = true

  private fun drawHold(canvas: Canvas, finger: Finger) {
    place(finger.key, finger.row, box)
    val top = above(box, dp(52))
    val cell = holdCell(finger.hold.size)
    box.set(
      finger.holdLeft - dp(4), top, finger.holdLeft + cell * finger.hold.size + dp(4),
      top + dp(52),
    )
    fill.color = look.float
    canvas.drawRoundRect(box, dp(14), dp(14), fill)
    text.typeface = Fonts.text(context)
    finger.hold.forEachIndexed { number, what ->
      box.set(
        finger.holdLeft + cell * number, top + dp(4),
        finger.holdLeft + cell * (number + 1), top + dp(48),
      )
      if (number == finger.chosen) {
        fill.color = look.accent
        canvas.drawRoundRect(box, dp(11), dp(11), fill)
      }
      val color = if (number == finger.chosen) look.onAccent else look.ink
      if (what.tool != null) {
        drawIcon(canvas, what.tool.icon, color)
        return@forEachIndexed
      }
      text.textSize = if (what.text.length > 1) dp(14) else dp(21)
      text.color = color
      write(canvas, what.text, box.centerX(), box.centerY())
    }
  }

  private fun holdCell(count: Int) = minOf(dp(42), (width - dp(8)) / count)

  private fun drawTrail(canvas: Canvas, finger: Finger) {
    line.reset()
    for (at in 0 until finger.path.size / 2) {
      val x = finger.path[at * 2]
      val y = finger.path[at * 2 + 1]
      if (at == 0) line.moveTo(x, y) else line.lineTo(x, y)
    }
    canvas.drawPath(line, trail)
  }

  // Fingers

  private fun find(x: Float, y: Float): Pair<Int, Typing.Key>? {
    val keys = keys ?: return null
    val number = (y / row()).toInt().coerceIn(0, keys.rows.size - 1)
    val at = x / columnWidth()
    // Beside a short row, the nearest key is meant.
    return keys.rows[number]
      .minByOrNull { maxOf(it.x - at, at - it.x - it.width, 0f) }
      ?.let { number to it }
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onTouchEvent(event: MotionEvent): Boolean {
    val index = event.actionIndex
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
        down(event.getPointerId(index), event.getX(index), event.getY(index))
      MotionEvent.ACTION_MOVE -> for (pointer in 0 until event.pointerCount) {
        val finger = fingers[event.getPointerId(pointer)] ?: continue
        for (past in 0 until event.historySize) {
          move(finger, event.getHistoricalX(pointer, past), event.getHistoricalY(pointer, past))
        }
        move(finger, event.getX(pointer), event.getY(pointer))
      }
      MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> up(event.getPointerId(index))
      MotionEvent.ACTION_CANCEL -> release()
    }
    invalidate()
    return true
  }

  private fun down(id: Int, x: Float, y: Float) {
    if (fingers.values.any { it.gliding }) return
    // Whoever types fast hits the next key before leaving the last one.
    fingers.entries.filter { it.value.key.does == Typing.Does.TYPE }.map { it.key }.forEach(::up)
    val (row, key) = find(x, y) ?: return
    val finger = Finger(key, row, x, y)
    finger.path += listOf(x, y)
    fingers[id] = finger
    Feel.tap(this)
    when (key.does) {
      Typing.Does.DELETE -> {
        on.onKey(key.does)
        main.postDelayed(repeat, FIRST_REPEAT)
      }
      Typing.Does.SHIFT -> on.onKey(key.does)
      // Handler.postDelayed only takes a token from Android 9 on.
      Typing.Does.TYPE, Typing.Does.GLOBE, Typing.Does.ENTER -> main.postAtTime({
        if (fingers[id] === finger && !finger.gliding) hold(id, finger)
      }, finger, SystemClock.uptimeMillis() + HOLD)
      else -> {}
    }
  }

  private fun hold(id: Int, finger: Finger) {
    if (finger.key.does == Typing.Does.GLOBE) {
      Feel.hold(this)
      fingers.remove(id)
      on.onHoldGlobe()
      invalidate()
      return
    }
    val all =
      if (finger.key.does == Typing.Does.ENTER) tools.map { Choice("", it) }
      else finger.key.hold(shift).map { Choice(it) }
    if (all.isEmpty()) return
    Feel.hold(this)
    place(finger.key, finger.row, box)
    val cell = holdCell(all.size)
    // The first one is above the finger, unless the edge is in the way.
    val most = width - cell * all.size - dp(4)
    finger.holdLeft = (box.centerX() - cell / 2).coerceIn(dp(4), maxOf(dp(4), most))
    finger.hold = all
    finger.chosen =
      ((box.centerX() - finger.holdLeft) / cell).toInt().coerceIn(0, all.size - 1)
    if (finger.chosen > 0) {
      // Then the likeliest one goes there instead.
      finger.hold = all.reversed()
      finger.holdLeft = (box.centerX() + cell / 2 - cell * all.size)
        .coerceIn(dp(4), maxOf(dp(4), most))
      finger.chosen =
        ((box.centerX() - finger.holdLeft) / cell).toInt().coerceIn(0, all.size - 1)
    }
    invalidate()
  }

  private fun move(finger: Finger, x: Float, y: Float) {
    val key = finger.key
    if (finger.hold.isNotEmpty()) {
      val cell = holdCell(finger.hold.size)
      finger.chosen =
        ((x - finger.holdLeft) / cell).toInt().coerceIn(0, finger.hold.size - 1)
      return
    }
    if (finger.gliding) {
      finger.path += listOf(x, y)
      return
    }
    if (key.does == Typing.Does.SPACE) {
      val from = finger.slid ?: if (abs(x - finger.x) > dp(14)) finger.x else return
      val step = dp(10)
      val steps = ((x - from) / step).toInt()
      finger.slid = from + steps * step
      repeat(abs(steps)) { on.onCursor(if (steps > 0) 1 else -1) }
      return
    }
    if (key.does == Typing.Does.DELETE) {
      if (finger.words == null && finger.x - x < dp(20)) return
      main.removeCallbacks(repeat)
      val words = ((finger.x - x) / dp(26)).toInt().coerceAtLeast(0)
      if (words == finger.words) return
      finger.words = words
      Feel.step(this)
      on.onSelectWords(words)
      return
    }
    if (key.does != Typing.Does.TYPE) return
    finger.path += listOf(x, y)
    val away = hypot(x - finger.x, y - finger.y)
    if (glides && isLetter(finger) && fingers.size == 1) {
      if (away > columnWidth() * 0.9f) {
        finger.gliding = true
        main.removeCallbacksAndMessages(finger)
      }
    } else if (away > columnWidth() * 0.6f) {
      // Correcting a bad aim before letting go.
      val (row, other) = find(x, y) ?: return
      if (row == finger.row && other.does == Typing.Does.TYPE) finger.key = other
    }
  }

  private fun isLetter(finger: Finger): Boolean {
    val letters = keys?.letters ?: -1
    return letters >= 0 && finger.row in letters..letters + 2
  }

  /** Columns and rows of the letters. */
  private fun column(x: Float) = x / columnWidth()
  private fun letterRow(y: Float) = y / row() - (keys?.letters ?: 0)

  private fun up(id: Int) {
    val finger = fingers.remove(id) ?: return
    main.removeCallbacksAndMessages(finger)
    val key = finger.key
    when {
      finger.gliding -> on.onGlide(
        FloatArray(finger.path.size) {
          if (it % 2 == 0) column(finger.path[it]) else letterRow(finger.path[it])
        },
        key.types(),
      )
      finger.hold.isNotEmpty() -> {
        val chosen = finger.hold[finger.chosen]
        if (chosen.tool != null) {
          on.onTool(chosen.tool)
        } else {
          // Rust makes the capitals, so it gets the small one.
          val at = key.hold(shift).indexOf(chosen.text)
          on.onType(key.hold(Typing.Shift.OFF).getOrNull(at) ?: chosen.text, -1f, -1f)
        }
      }
      key.does == Typing.Does.TYPE ->
        if (isLetter(finger)) {
          on.onType(key.types(), maxOf(column(finger.x), 0f), letterRow(finger.y))
        } else {
          on.onType(key.types(), -1f, -1f)
        }
      key.does == Typing.Does.DELETE -> {
        main.removeCallbacks(repeat)
        if (finger.words != null) on.onDeleteSelected()
      }
      key.does == Typing.Does.SHIFT || finger.slid != null -> {}
      else -> on.onKey(key.does)
    }
  }

  private val repeat = object : Runnable {
    override fun run() {
      on.onKey(Typing.Does.DELETE)
      main.postDelayed(this, NEXT_REPEAT)
    }
  }

  /** Forgets the fingers without typing anything. */
  private fun release() {
    main.removeCallbacks(repeat)
    if (fingers.values.any { (it.words ?: 0) > 0 }) on.onSelectWords(0)
    fingers.values.forEach { main.removeCallbacksAndMessages(it) }
    fingers.clear()
  }

  override fun onDetachedFromWindow() {
    release()
    super.onDetachedFromWindow()
  }

  // For those who can't see the keys

  override fun dispatchHoverEvent(event: MotionEvent) =
    touch.dispatchHoverEvent(event) || super.dispatchHoverEvent(event)

  private fun name(key: Typing.Key): String = when (key.does) {
    Typing.Does.TYPE -> label(key)
    Typing.Does.SPACE -> context.getString(R.string.keyboard_space)
    Typing.Does.DELETE -> context.getString(R.string.keyboard_backspace)
    Typing.Does.ENTER -> context.getString(R.string.keyboard_enter)
    Typing.Does.GLOBE -> context.getString(R.string.keyboard_language)
    Typing.Does.LETTERS -> context.getString(R.string.keyboard_letters)
    Typing.Does.SYMBOLS -> context.getString(R.string.keyboard_symbols)
    Typing.Does.MORE_SYMBOLS -> context.getString(R.string.keyboard_more_symbols)
    Typing.Does.SHIFT -> context.getString(
      when (shift) {
        Typing.Shift.OFF -> R.string.keyboard_shift
        Typing.Shift.ONCE -> R.string.keyboard_shift_on
        Typing.Shift.LOCK -> R.string.keyboard_shift_lock
      },
    )
  }

  private inner class Touch : ExploreByTouchHelper(this) {
    private fun at(id: Int): Pair<Int, Typing.Key>? {
      val row = id / 100
      return keys?.rows?.getOrNull(row)?.getOrNull(id % 100)?.let { row to it }
    }

    override fun getVirtualViewAt(x: Float, y: Float): Int {
      val (row, key) = find(x, y) ?: return HOST_ID
      return row * 100 + (keys?.rows?.get(row)?.indexOf(key) ?: 0)
    }

    override fun getVisibleVirtualViews(ids: MutableList<Int>) {
      keys?.rows?.forEachIndexed { number, row ->
        row.indices.forEach { ids.add(number * 100 + it) }
      }
    }

    @Suppress("DEPRECATION")
    override fun onPopulateNodeForVirtualView(id: Int, node: AccessibilityNodeInfoCompat) {
      val found = at(id)
      val bounds = Rect(0, 0, 1, 1)
      if (found != null) {
        place(found.second, found.first, box)
        box.round(bounds)
      }
      node.contentDescription = found?.let { name(it.second) } ?: ""
      node.className = "android.widget.Button"
      node.addAction(AccessibilityNodeInfoCompat.ACTION_CLICK)
      if (found?.second?.does == Typing.Does.ENTER) {
        // Nobody can slide to them without seeing them.
        tools.forEach {
          node.addAction(AccessibilityActionCompat(it.label, context.getString(it.label)))
        }
      }
      node.setBoundsInParent(bounds)
    }

    override fun onPerformActionForVirtualView(id: Int, action: Int, more: Bundle?): Boolean {
      Tool.entries.find { it.label == action }?.let {
        on.onTool(it)
        return true
      }
      if (action != AccessibilityNodeInfoCompat.ACTION_CLICK) return false
      val (_, key) = at(id) ?: return false
      if (key.does == Typing.Does.TYPE) on.onType(key.types(), -1f, -1f) else on.onKey(key.does)
      return true
    }
  }

  private companion object {
    const val HOLD = 330L
    const val FIRST_REPEAT = 400L
    const val NEXT_REPEAT = 50L
  }
}
