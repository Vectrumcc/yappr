package io.github.johannso.yappr

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.SystemClock
import android.view.View
import kotlin.math.min

/** Time and voice for the dots, which Rust computes (`crates/yappr-dots`). */
class DotClock {
  private val started = SystemClock.elapsedRealtime()
  private var count = -1L
  private var since = started

  /** In sixteenths of a second. */
  fun frame() =
    if (still()) 5f else (SystemClock.elapsedRealtime() - started) / 1000f * FPS

  /** How much of a sixteenth has passed since the last level. */
  fun part(): Float {
    val now = SystemClock.elapsedRealtime()
    val latest = Phone.levels()
    if (latest != count) {
      count = latest
      since = now
    }
    return min((now - since) / 1000f * FPS, 1f)
  }

  companion object {
    const val FPS = 16f

    /** Someone turned animations off in Android's settings. */
    fun still() = !ValueAnimator.areAnimatorsEnabled()
  }
}

/** The large display. It shows the dots around the cursor, as many as fit. */
class DotsView(context: Context, private val look: Theme) : View(context) {
  enum class Scene { IDLE, VOICE, WRITING, FAILED }

  private var clock = DotClock()
  private var before: FloatArray? = null
  private var shown: FloatArray? = null
  private var changedAt = 0L
  private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

  var scene = Scene.IDLE
    set(value) {
      if (field == value) return
      field = value
      before = shown
      changedAt = SystemClock.elapsedRealtime()
      clock = DotClock()
      invalidate()
    }

  override fun onDraw(canvas: Canvas) {
    val part = if (scene == Scene.VOICE) clock.part() else 0f
    val dots = Phone.dots(scene.ordinal, clock.frame() % 64f, part, look.dots) ?: return
    val blend = (SystemClock.elapsedRealtime() - changedAt) / 220f
    before?.takeIf { blend < 1f && it.size == dots.size }?.let { old ->
      for (i in dots.indices) dots[i] = old[i] + (dots[i] - old[i]) * blend
    } ?: run { before = null }
    shown = dots

    val pitch = height / ROWS.toFloat()
    val columns = min(WIDTH, (width / pitch).toInt())
    // The cursor is a little right of the middle, as on the desktop.
    val first = (CURSOR + 1 - columns * 0.62f).toInt().coerceIn(0, WIDTH - columns)
    val left = (width - columns * pitch) / 2f
    for (row in 0 until ROWS) {
      for (column in 0 until columns) {
        val at = (row * WIDTH + first + column) * 5
        // Towards the edges of what fits, they fade.
        val edge = min(column, columns - 1 - column)
        val fade = min(1f, (edge + 1) / 4f)
        paint.color = Color.argb(
          dots[at + 1] * fade, dots[at + 2], dots[at + 3], dots[at + 4],
        )
        canvas.drawCircle(
          left + (column + 0.5f) * pitch, (row + 0.5f) * pitch, dots[at] * pitch, paint,
        )
      }
    }
    if (!DotClock.still() || scene == Scene.VOICE) {
      postInvalidateDelayed(if (scene == Scene.VOICE) 0 else 33)
    }
  }

  private companion object {
    const val WIDTH = 57
    const val ROWS = 13
    const val CURSOR = 35
  }
}
