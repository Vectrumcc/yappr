package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.Icon
import android.os.Build
import android.util.Size
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InlineSuggestionsRequest
import android.view.inputmethod.InlineSuggestionsResponse
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.inline.InlineContentView
import android.widget.inline.InlinePresentationSpec
import androidx.annotation.RequiresApi
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.common.ImageViewStyle
import androidx.autofill.inline.common.TextViewStyle
import androidx.autofill.inline.common.ViewStyle
import androidx.autofill.inline.v1.InlineSuggestionUi
import kotlin.math.roundToInt

/**
 * Suggestions of a password manager. Android draws them, so that the keyboard
 * never learns what they say. Phones have them from Android 11 on.
 */
@RequiresApi(Build.VERSION_CODES.R)
object Autofill {
  private const val MOST = 5

  /** How they are to look. */
  @SuppressLint("RestrictedApi")
  fun request(context: Context, look: Theme): InlineSuggestionsRequest {
    fun dp(value: Int) = (value * context.resources.displayMetrics.density).roundToInt()
    val chip = Icon.createWithResource(context, R.drawable.keyboard_chip)
      .setTintList(ColorStateList.valueOf(look.raised))
    val around = ViewStyle.Builder().setBackground(chip).setPadding(dp(12), 0, dp(12), 0).build()
    val style = InlineSuggestionUi.newStyleBuilder()
      .setSingleIconChipStyle(around)
      .setChipStyle(around)
      .setStartIconStyle(ImageViewStyle.Builder().setLayoutMargin(0, 0, 0, 0).build())
      .setTitleStyle(
        TextViewStyle.Builder().setTextColor(look.ink).setTextSize(15f)
          .setLayoutMargin(dp(6), 0, dp(6), 0).build(),
      )
      .setSubtitleStyle(
        TextViewStyle.Builder().setTextColor(look.ink3).setTextSize(13f)
          .setLayoutMargin(0, 0, dp(6), 0).build(),
      )
      .setEndIconStyle(ImageViewStyle.Builder().setLayoutMargin(0, 0, 0, 0).build())
      .build()
    val styles = UiVersions.newStylesBuilder().addStyle(style).build()
    val spec = InlinePresentationSpec
      .Builder(Size(dp(40), dp(40)), Size(dp(260), dp(40)))
      .setStyle(styles)
      .build()
    return InlineSuggestionsRequest.Builder(listOf(spec)).setMaxSuggestionCount(MOST).build()
  }

  /** Makes a view of each, which takes a moment, and then gives all of them. */
  fun show(context: Context, response: InlineSuggestionsResponse, done: (List<View>) -> Unit) {
    val all = response.inlineSuggestions.take(MOST)
    val views = arrayOfNulls<View>(all.size)
    var left = all.size
    if (left == 0) return done(emptyList())
    val height = (40 * context.resources.displayMetrics.density).roundToInt()
    all.forEachIndexed { at, suggestion ->
      val size = Size(ViewGroup.LayoutParams.WRAP_CONTENT, height)
      suggestion.inflate(context, size, context.mainExecutor) { view: InlineContentView? ->
        views[at] = view
        left -= 1
        if (left == 0) done(views.filterNotNull())
      }
    }
  }
}

/** A row of them. They lie above the window, so nothing else would cut them off. */
@SuppressLint("ViewConstructor")
class AutofillRow(context: Context) : HorizontalScrollView(context) {
  private val row = LinearLayout(context)
  private val seen = Rect()

  init {
    isHorizontalScrollBarEnabled = false
    setBackgroundColor(Color.TRANSPARENT)
    addView(row, LayoutParams(-2, -1))
    setOnScrollChangeListener { _, _, _, _, _ -> cut() }
  }

  var views: List<View> = emptyList()
    set(value) {
      field = value
      row.removeAllViews()
      val gap = (4 * resources.displayMetrics.density).roundToInt()
      value.forEach {
        (it.parent as? ViewGroup)?.removeView(it)
        // Android measured it. The view itself doesn't know how big it is.
        val size = it.layoutParams ?: ViewGroup.LayoutParams(-2, -2)
        val place = LinearLayout.LayoutParams(size.width, size.height)
        place.marginEnd = gap
        place.gravity = Gravity.CENTER_VERTICAL
        row.addView(it, place)
      }
      scrollTo(0, 0)
    }

  override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
    super.onLayout(changed, left, top, right, bottom)
    cut()
  }

  private fun cut() = views.forEach {
    seen.set(scrollX - it.left, 0, scrollX - it.left + width, it.height)
    // Nothing of it is there, which an empty place can't say.
    val there = seen.intersect(0, 0, it.width, it.height)
    it.visibility = if (there || it.width == 0) View.VISIBLE else View.INVISIBLE
    if (there) it.clipBounds = Rect(seen)
  }
}
