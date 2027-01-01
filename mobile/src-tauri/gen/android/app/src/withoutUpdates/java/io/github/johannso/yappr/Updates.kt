package io.github.johannso.yappr

import android.app.Activity

/** For apps that something else updates, see `mobile/README.md`. */
object Updates {
  fun open(@Suppress("UNUSED_PARAMETER") activity: Activity) {}

  /** Nothing for the screens. They show nothing about updates then. */
  val bridge: Any? = null
}
