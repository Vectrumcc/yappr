package io.github.johannso.yappr

import android.content.Context
import android.graphics.Paint

/** The emoji this phone can draw, and what someone last used and chose. */
class Emojis(context: Context) {
  private val saved = context.getSharedPreferences("emoji", Context.MODE_PRIVATE)
  private val all = known ?: read(context).also { known = it }

  /** They come from `crates/yappr-phone/words`. */
  private class All(
    /** What a group is called, and what is in it. */
    val groups: List<Pair<String, List<String>>>,
    /** The lightest one of those with skin. */
    val light: Map<String, String>,
  )

  val groups get() = all.groups

  /** The colour of skin someone chose, or nothing for yellow. */
  private var tone
    get() = saved.getString("tone", "").orEmpty()
    set(value) = saved.edit().putString("tone", value).apply()

  /** In the chosen colour. */
  fun toned(sign: String) = colour(sign, tone)

  private fun colour(sign: String, tone: String) =
    if (tone.isEmpty()) sign else all.light[sign]?.replace(LIGHTEST, tone) ?: sign

  /** In every colour there is, or nothing if it has none. */
  fun colours(sign: String) =
    if (sign in all.light) (listOf("") + TONES).map { colour(sign, it) } else emptyList()

  /** From now on, all of them are like the one at this place of [colours]. */
  fun choose(at: Int) {
    tone = TONES.getOrElse(at - 1) { "" }
  }

  fun recent() = saved.getString("recent", "").orEmpty().split(' ').filter { it.isNotEmpty() }

  fun used(sign: String) {
    val recent = (listOf(sign) + recent().filter { it != sign }).take(MOST_RECENT)
    saved.edit().putString("recent", recent.joinToString(" ")).apply()
  }

  companion object {
    private const val MOST_RECENT = 40
    private const val LIGHTEST = "\uD83C\uDFFB"
    private val TONES =
      listOf(LIGHTEST, "\uD83C\uDFFC", "\uD83C\uDFFD", "\uD83C\uDFFE", "\uD83C\uDFFF")
    @Volatile private var known: All? = null
    private val paint = Paint()

    fun canDraw(sign: String) = paint.hasGlyph(sign)

    private fun read(context: Context): All {
      val groups = mutableListOf<Pair<String, MutableList<String>>>()
      val light = HashMap<String, String>()
      context.assets.open("emoji.txt").bufferedReader().forEachLine { line ->
        if (line.startsWith("# ")) {
          groups += line.substring(2) to mutableListOf()
          return@forEachLine
        }
        val signs = line.split('\t')
        if (!canDraw(signs[0])) return@forEachLine
        groups.lastOrNull()?.second?.add(signs[0])
        signs.getOrNull(1)?.takeIf(::canDraw)?.let { light[signs[0]] = it }
      }
      return All(groups.filter { it.second.isNotEmpty() }, light)
    }
  }
}
