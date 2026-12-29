package io.github.johannso.yappr

import android.content.Context
import android.content.res.Configuration

/**
 * The desktop's colours. Written by a test from crates/yappr/src/ui/theme.rs. Change it there, then run:
 * YAPPR_WRITE_THEME=1 cargo test -p yappr the_phone_has_the_same_colours
 */
class Theme private constructor(
  val canvas: Int,
  val panel: Int,
  val raised: Int,
  val field: Int,
  val fieldInRow: Int,
  val float: Int,
  val hover: Int,
  val selected: Int,
  val line: Int,
  val lineStrong: Int,
  val ink: Int,
  val ink2: Int,
  val ink3: Int,
  val accent: Int,
  val accentInk: Int,
  val accentSoft: Int,
  val onAccent: Int,
  val cream: Int,
  val live: Int,
  val liveSoft: Int,
  val ring: Int,
  val ringSoft: Int,
  val danger: Int,
  val dangerSoft: Int,
  val pill: Int,
  val onPill: Int,
  val onPillSoft: Int,
  /** Voice, cursor, text, failed and off, as red, green and blue. */
  val dots: FloatArray,
) {
  companion object {
    val dark = Theme(
      canvas = 0xFF121116.toInt(),
      panel = 0xFF1C1B22.toInt(),
      raised = 0xFF292731.toInt(),
      field = 0xFF131218.toInt(),
      fieldInRow = 0xFF131218.toInt(),
      float = 0xFF3A3645.toInt(),
      hover = 0x0FFFFFFF.toInt(),
      selected = 0x1AFFFFFF.toInt(),
      line = 0x14FFFFFF.toInt(),
      lineStrong = 0x2EFFFFFF.toInt(),
      ink = 0xFFF7F3EC.toInt(),
      ink2 = 0xFFC2BECA.toInt(),
      ink3 = 0xFF9A96A5.toInt(),
      accent = 0xFFA0C9FF.toInt(),
      accentInk = 0xFFA0C9FF.toInt(),
      accentSoft = 0x26A0C9FF.toInt(),
      onAccent = 0xFF121116.toInt(),
      cream = 0xFFF7F3EC.toInt(),
      live = 0xFF74DDA2.toInt(),
      liveSoft = 0x2974DDA2.toInt(),
      ring = 0xFFFFB53D.toInt(),
      ringSoft = 0x26FFB53D.toInt(),
      danger = 0xFFFF7F75.toInt(),
      dangerSoft = 0x26FF7F75.toInt(),
      pill = 0xFF08080A.toInt(),
      onPill = 0xFFF7F3EC.toInt(),
      onPillSoft = 0x24FFFFFF.toInt(),
      dots = floatArrayOf(
        0.9686f, 0.9529f, 0.9255f,
        0.4549f, 0.8667f, 0.6353f,
        0.6275f, 0.7882f, 1.0000f,
        1.0000f, 0.4980f, 0.4588f,
        0.6039f, 0.5882f, 0.6471f,
      ),
    )

    val light = Theme(
      canvas = 0xFFD3E5FF.toInt(),
      panel = 0xFFFFFFFF.toInt(),
      raised = 0xFFEDF3FE.toInt(),
      field = 0xFFE3EDFE.toInt(),
      fieldInRow = 0xFFFFFFFF.toInt(),
      float = 0xFFC6DCFF.toInt(),
      hover = 0x1A2F6FD6.toInt(),
      selected = 0x302F6FD6.toInt(),
      line = 0x241D3F7A.toInt(),
      lineStrong = 0x4D1D3F7A.toInt(),
      ink = 0xFF1A1922.toInt(),
      ink2 = 0xFF45475A.toInt(),
      ink3 = 0xFF585B72.toInt(),
      accent = 0xFFA0C9FF.toInt(),
      accentInk = 0xFF1D57B0.toInt(),
      accentSoft = 0x382F6FD6.toInt(),
      onAccent = 0xFF1A1922.toInt(),
      cream = 0xFFF7F3EC.toInt(),
      live = 0xFF0E6A38.toInt(),
      liveSoft = 0x403CC983.toInt(),
      ring = 0xFF8F4500.toInt(),
      ringSoft = 0x4DFFB53D.toInt(),
      danger = 0xFFB3261B.toInt(),
      dangerSoft = 0x40FF7F75.toInt(),
      pill = 0xFF08080A.toInt(),
      onPill = 0xFFF7F3EC.toInt(),
      onPillSoft = 0x24FFFFFF.toInt(),
      dots = floatArrayOf(
        0.1020f, 0.0980f, 0.1333f,
        0.1020f, 0.6196f, 0.3451f,
        0.1843f, 0.4353f, 0.8392f,
        0.8392f, 0.2275f, 0.1725f,
        0.3294f, 0.4078f, 0.5882f,
      ),
    )

    /** What the phone is set to. */
    fun of(context: Context): Theme {
      val mode = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
      return if (mode == Configuration.UI_MODE_NIGHT_NO) light else dark
    }
  }
}
