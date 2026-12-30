package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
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
import android.widget.PopupWindow
import android.widget.TextView
import kotlin.math.roundToInt

/** Emoji where the keys were. */
@SuppressLint("ViewConstructor")
class EmojiView(
  context: Context,
  private val look: Theme,
  private val emojis: Emojis,
  private val onType: (String) -> Unit,
  private val onDelete: () -> Unit,
  private val onSearch: () -> Unit,
  private val onBack: () -> Unit,
) : LinearLayout(context) {
  private val main = Handler(Looper.getMainLooper())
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
          onType((it as TextView).text.toString())
        }
      }
      val sign = shown[at]
      view.text = emojis.toned(sign)
      val colours = emojis.colours(sign)
      if (colours.isEmpty()) {
        view.setOnLongClickListener(null)
        view.isLongClickable = false
      } else {
        view.setOnLongClickListener { showColours(it, colours); true }
      }
      return view
    }
  }

  private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

  private fun pressed() = RippleDrawable(
    ColorStateList.valueOf(look.selected),
    null,
    GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(look.ink) },
  )

  private var popup: PopupWindow? = null

  /** The colours of skin above an emoji. */
  private fun showColours(over: View, colours: List<String>) {
    val cell = minOf(dp(48), (width - dp(16)) / colours.size)
    val row = LinearLayout(context).apply {
      setPadding(dp(4), dp(4), dp(4), dp(4))
      background = GradientDrawable().apply {
        cornerRadius = dp(14).toFloat()
        setColor(look.float)
      }
    }
    val popup = PopupWindow(row, cell * colours.size + dp(8), dp(56), true)
    colours.forEachIndexed { at, sign ->
      val view = TextView(context).apply {
        text = sign
        textSize = 25f
        gravity = Gravity.CENTER
        background = pressed()
        setOnClickListener {
          it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
          emojis.choose(at)
          popup.dismiss()
          signs.notifyDataSetChanged()
          onType(sign)
        }
      }
      row.addView(view, LayoutParams(cell, dp(48)))
    }
    this.popup = popup
    val place = IntArray(2).also(over::getLocationInWindow)
    val left = place[0] + over.width / 2 - popup.width / 2
    popup.showAtLocation(
      this, Gravity.NO_GRAVITY,
      left.coerceIn(dp(4), maxOf(dp(4), width - popup.width - dp(4))), place[1] - dp(56),
    )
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
    val search = icon(R.drawable.ic_keyboard_search, R.string.keyboard_find_emoji)
    search.background = pressed()
    search.setOnClickListener { onSearch() }
    row.addView(search, LayoutParams(0, dp(44), 1f))
    tab(row, icon(R.drawable.ic_keyboard_recent, R.string.keyboard_recent)) { emojis.recent() }
    emojis.groups.forEach { (name, signs) ->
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
    tabs[if (emojis.recent().isEmpty()) 1 else 0].performClick()
  }

  private fun icon(icon: Int, label: Int) = ImageButton(context).apply {
    setImageResource(icon)
    imageTintList = ColorStateList.valueOf(look.ink2)
    contentDescription = context.getString(label)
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
    popup?.dismiss()
    super.onDetachedFromWindow()
  }
}
