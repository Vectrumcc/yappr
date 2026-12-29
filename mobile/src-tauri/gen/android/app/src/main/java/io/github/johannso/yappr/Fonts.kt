package io.github.johannso.yappr

import android.content.Context
import android.graphics.Typeface

/** The desktop's fonts, straight from `assets/fonts`. */
object Fonts {
  private val known = mutableMapOf<String, Typeface>()

  private fun get(context: Context, file: String) =
    known.getOrPut(file) { Typeface.createFromAsset(context.assets, file) }

  /** For headings and buttons. */
  fun display(context: Context) = get(context, "Fredoka-500.ttf")
  fun text(context: Context) = get(context, "Nunito-600.ttf")
}
