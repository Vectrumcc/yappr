package io.github.johannso.yappr

object Words {
  /** Sets a text off from the character before it. */
  fun spaced(text: String, before: Char?) =
    if (before != null && !before.isWhitespace() && before !in "([{\"'" &&
      text.isNotEmpty() && text[0] !in ".,!?;:)"
    ) {
      " $text"
    } else {
      text
    }
}
