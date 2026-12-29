package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Paint
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.GridView
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/** Emoji where the keys were. They come from `crates/yappr-phone/words`. */
@SuppressLint("ViewConstructor")
class EmojiView(
  context: Context,
  private val look: Theme,
  /** Nothing is remembered from a private tab. */
  private val remember: Boolean,
  private val onType: (String) -> Unit,
  private val onDelete: () -> Unit,
  private val onBack: () -> Unit,
) : LinearLayout(context) {
  private val main = Handler(Looper.getMainLooper())
  private val saved = context.getSharedPreferences("emoji", Context.MODE_PRIVATE)
  private val groups = all(context)
  private var shown: List<String> = emptyList()
  private val tabs = mutableListOf<View>()

  private val grid = GridView(context).apply {
    numColumns = GridView.AUTO_FIT
    columnWidth = dp(44)
    stretchMode = GridView.STRETCH_COLUMN_WIDTH
    selector = context.getDrawable(android.R.color.transparent)
    isVerticalScrollBarEnabled = false
  }
  private val signs = object : BaseAdapter() {
    override fun getCount() = shown.size
    override fun getItem(at: Int) = shown[at]
    override fun getItemId(at: Int) = at.toLong()
    override fun getView(at: Int, old: View?, parent: ViewGroup): View {
      val view = old as? TextView ?: TextView(context).apply {
        textSize = 25f
        gravity = Gravity.CENTER
        setTextColor(look.ink)
        height = dp(44)
        background = pressed()
        setOnClickListener {
          it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          val sign = (it as TextView).text.toString()
          used(sign)
          onType(sign)
        }
      }
      view.text = shown[at]
      return view
    }
  }

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  private fun pressed() = RippleDrawable(
    ColorStateList.valueOf(look.selected),
    null,
    GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(look.ink) },
  )

  private fun recent() = saved.getString("recent", "").orEmpty().split(' ').filter { it.isNotEmpty() }

  private fun used(sign: String) {
    if (!remember) return
    val recent = (listOf(sign) + recent().filter { it != sign }).take(MOST_RECENT)
    saved.edit().putString("recent", recent.joinToString(" ")).apply()
  }

  init {
    orientation = VERTICAL
    grid.adapter = signs
    addView(grid, LayoutParams(-1, 0, 1f))
    val row = LinearLayout(context)
    row.addView(
      TextView(context).apply {
        text = "ABC"
        textSize = 15f
        typeface = Fonts.text(context)
        gravity = Gravity.CENTER
        setTextColor(look.ink2)
        background = pressed()
        contentDescription = context.getString(R.string.keyboard_letters)
        setOnClickListener { onBack() }
      },
      LayoutParams(dp(52), dp(44)),
    )
    val recent = ImageButton(context).apply {
      setImageResource(R.drawable.ic_keyboard_recent)
      imageTintList = ColorStateList.valueOf(look.ink2)
      contentDescription = context.getString(R.string.keyboard_recent)
    }
    tab(row, recent) { recent() }
    groups.forEach { (name, signs) ->
      val first = TextView(context).apply {
        text = signs.first()
        textSize = 17f
        gravity = Gravity.CENTER
        setTextColor(look.ink)
        contentDescription = name
      }
      tab(row, first) { signs }
    }
    row.addView(delete(), LayoutParams(dp(48), dp(44)))
    addView(row, LayoutParams(-1, dp(46)))
    tabs[if (recent().isEmpty()) 1 else 0].performClick()
  }

  private fun tab(row: LinearLayout, tab: View, signs: () -> List<String>) {
    tabs += tab
    tab.background = pressed()
    tab.setOnClickListener { chosen ->
      tabs.forEach {
        it.background = if (it === chosen) {
          GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(look.raised) }
        } else {
          pressed()
        }
      }
      shown = signs()
      this.signs.notifyDataSetChanged()
      grid.setSelection(0)
    }
    row.addView(tab, LayoutParams(0, dp(44), 1f))
  }

  /** Goes on while it's held. */
  @SuppressLint("ClickableViewAccessibility")
  private fun delete() = ImageButton(context).apply {
    setImageResource(R.drawable.ic_keyboard_backspace)
    imageTintList = ColorStateList.valueOf(look.ink2)
    background = pressed()
    contentDescription = context.getString(R.string.keyboard_backspace)
    setOnClickListener { onDelete() }
    setOnTouchListener { view, event ->
      when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          onDelete()
          main.postDelayed(repeat, 400)
        }
        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> main.removeCallbacks(repeat)
      }
      true
    }
  }

  private val repeat = object : Runnable {
    override fun run() {
      onDelete()
      main.postDelayed(this, 50)
    }
  }

  override fun onDetachedFromWindow() {
    main.removeCallbacks(repeat)
    super.onDetachedFromWindow()
  }

  private companion object {
    const val MOST_RECENT = 40
    private var known: List<Pair<String, List<String>>>? = null

    /** Those this phone can draw, by group. */
    fun all(context: Context): List<Pair<String, List<String>>> = known ?: run {
      val paint = Paint()
      val groups = mutableListOf<Pair<String, MutableList<String>>>()
      context.assets.open("emoji.txt").bufferedReader().forEachLine { line ->
        if (line.startsWith("# ")) {
          groups += line.substring(2) to mutableListOf()
        } else if (paint.hasGlyph(line)) {
          groups.lastOrNull()?.second?.add(line)
        }
      }
      groups.filter { it.second.isNotEmpty() }.also { known = it }
    }
  }
}
