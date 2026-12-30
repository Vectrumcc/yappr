package io.github.johannso.yappr

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.view.HapticFeedbackConstants
import android.view.View
import org.json.JSONObject

/** The settings Rust keeps that matter to the views, and how the keys feel. */
object Feel {
  enum class Vibration { OFF, PHONE, LIGHT, STRONG }

  private var read = ""
  private var vibration = Vibration.PHONE
  /** How high a key is, compared to the usual. */
  var height = 1f
    private set
  var oneHanded = false
    private set
  var left = false
    private set
  /** Whether what was copied is kept for a while. */
  var clipboard = false
    private set

  /** [settings] is [Phone.keyboard]. */
  fun read(settings: String) {
    if (read == settings || settings.isEmpty()) return
    read = settings
    val all = JSONObject(settings)
    vibration = Vibration.entries.find { it.name.lowercase() == all.optString("vibration") }
      ?: Vibration.PHONE
    height = when (all.optString("size")) {
      "small" -> 0.87f
      "large" -> 1.15f
      else -> 1f
    }
    oneHanded = all.optBoolean("one_handed")
    left = all.optString("hand") == "left"
    clipboard = all.optBoolean("clipboard")
  }

  /** A key was touched. */
  fun tap(view: View) = feel(view, HapticFeedbackConstants.KEYBOARD_TAP, 12)
  /** It was held for long enough. */
  fun hold(view: View) = feel(view, HapticFeedbackConstants.LONG_PRESS, 25)
  /** One more step of a slide. */
  fun step(view: View) = feel(view, HapticFeedbackConstants.CLOCK_TICK, 8)

  private fun feel(view: View, usual: Int, length: Long) {
    when (vibration) {
      Vibration.OFF -> {}
      Vibration.PHONE -> view.performHapticFeedback(usual)
      Vibration.LIGHT -> vibrate(view.context, length, 60)
      Vibration.STRONG -> vibrate(view.context, length * 2, 255)
    }
  }

  private fun vibrate(context: Context, length: Long, strength: Int) {
    @Suppress("DEPRECATION")
    val vibrator = context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator ?: return
    // Phones that know only one strength still feel the difference in length.
    val effect = when {
      Build.VERSION.SDK_INT >= 29 && !vibrator.hasAmplitudeControl() ->
        VibrationEffect.createPredefined(
          if (strength > 100) VibrationEffect.EFFECT_HEAVY_CLICK else VibrationEffect.EFFECT_TICK,
        )
      vibrator.hasAmplitudeControl() -> VibrationEffect.createOneShot(length, strength)
      else -> VibrationEffect.createOneShot(length, VibrationEffect.DEFAULT_AMPLITUDE)
    }
    vibrator.vibrate(effect)
  }
}
