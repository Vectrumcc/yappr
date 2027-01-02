package io.github.johannso.yappr

import android.app.Activity
import android.app.Application
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.JavascriptInterface
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlin.concurrent.thread

/**
 * Android's part of updating the app. When to look, what counts as a new
 * version and whether a file may be installed is decided in Rust
 * (`crates/yappr-phone/src/update`), which also downloads it and checks who
 * signed it. The names in `android.rs` are the same.
 */
object Updates {
  private lateinit var app: Context
  private var started = false
  /** The app, while it's on the screen. Only the main thread touches it. */
  private var screen: Activity? = null
  /** What Android was given and hasn't finished. */
  @Volatile private var session = NONE
  /** What Android asks someone right now. Only the main thread touches it. */
  private var question: Question? = null

  /** @property progress how far the installation was before someone confirmed it. */
  private class Question(val run: Long, val session: Int, val progress: Float)

  private val installer get() = app.packageManager.packageInstaller

  /** After [Phone.open]. Only the first time does more than remember the screen. */
  fun open(activity: Activity) {
    if (started) return
    app = activity.applicationContext
    val version = installed().versionName ?: return
    activity.application.registerActivityLifecycleCallbacks(Screens)
    started = nativeOpen(app.dataDir.resolve("yappr").absolutePath, version)
  }

  /** What `mobile/src/android.ts` calls `YapprUpdates`. */
  val bridge: Any = object {
    /** Whether Android lets Yappr hand it apps, or asks about that first. */
    @JavascriptInterface
    fun allowed() = app.packageManager.canRequestPackageInstalls()

    /** Someone tapped "Update". */
    @JavascriptInterface
    fun install() {
      thread(name = "yappr-update") { update() }
    }

    @JavascriptInterface
    fun cancel() {
      nativeCancel()
      abandon(session)
    }
  }

  private fun update() {
    val run = nativeBegin()
    if (run == 0L) return
    try {
      val genuine = JSONObject(nativeGet(run) ?: return)
      val file = File(genuine.getString("file"))
      val new = app.packageManager.getPackageArchiveInfo(file.path, SIGNERS)
      if (!nativeAllow(run, describe(installed()), new?.let(::describe))) return
      hand(run, file, genuine.getString("sha256"))
    } catch (e: IOException) {
      // Android found no room for it.
      Log.w(TAG, "the update can't be handed over", e)
      fail(run, PackageInstaller.STATUS_FAILURE_STORAGE)
    } catch (e: Exception) {
      Log.w(TAG, "the update can't be installed", e)
      fail(run, PackageInstaller.STATUS_FAILURE)
    }
  }

  private fun fail(run: Long, status: Int) {
    abandon(session)
    nativeEnded(run, status, NOT_ASKED)
  }

  private fun installed(): PackageInfo =
    app.packageManager.getPackageInfo(app.packageName, SIGNERS)

  /** `App` in Rust. */
  private fun describe(info: PackageInfo): String {
    @Suppress("DEPRECATION")
    val code = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
    @Suppress("DEPRECATION")
    val signers = (if (Build.VERSION.SDK_INT >= 28) info.signingInfo?.apkContentsSigners else null)
      ?: info.signatures ?: emptyArray()
    val sums = signers.map { hex(MessageDigest.getInstance("SHA-256").digest(it.toByteArray())) }
    return JSONObject()
      .put("package", info.packageName)
      .put("version", info.versionName ?: "")
      .put("code", code)
      .put("signers", JSONArray(sums))
      .toString()
  }

  /**
   * Copies the file into Android's own storage, where no other app can reach
   * it, and lets Android ask. Only the bytes that were checked get that far.
   */
  private fun hand(run: Long, file: File, sha256: String) {
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(app.packageName)
    params.setSize(file.length())
    params.setInstallReason(PackageManager.INSTALL_REASON_USER)
    // Later Androids would let an app update itself without asking.
    if (Build.VERSION.SDK_INT >= 31) {
      params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
    }
    // What an app that was closed left behind only takes up space. Not sooner:
    // some Androids close the app while someone is still answering them.
    installer.mySessions.forEach { abandon(it.sessionId) }
    val id = installer.createSession(params)
    session = id
    installer.openSession(id).use { open ->
      val sum = MessageDigest.getInstance("SHA-256")
      open.openWrite("yappr.apk", 0, file.length()).use { out ->
        file.inputStream().use { from ->
          val buffer = ByteArray(1 shl 16)
          while (true) {
            val n = from.read(buffer)
            if (n < 0) break
            sum.update(buffer, 0, n)
            out.write(buffer, 0, n)
          }
        }
        open.fsync(out)
      }
      if (hex(sum.digest()) != sha256) return fail(run, PackageInstaller.STATUS_FAILURE_INVALID)
      if (!nativeQuiet(run)) return abandon(id)
      val answer = Intent(app, UpdateReceiver::class.java).putExtra(EXTRA_RUN, run)
        .putExtra(EXTRA_SESSION, id)
      // Android adds how it went, so it has to be allowed to change this.
      val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
      val pending = PendingIntent.getBroadcast(
        app, id, answer, PendingIntent.FLAG_UPDATE_CURRENT or mutable,
      )
      open.commit(pending.intentSender)
    }
  }

  /** What Android says about the installation. On the main thread. */
  internal fun hear(intent: Intent) {
    // About one that was given up. Android may also say things twice.
    val id = intent.getIntExtra(EXTRA_SESSION, NONE)
    if (!started || id != session) return
    val run = intent.getLongExtra(EXTRA_RUN, 0)
    val status =
      intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    @Suppress("DEPRECATION")
    val ask: Intent? = intent.getParcelableExtra(Intent.EXTRA_INTENT)
    if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
      val activity = screen
      if (ask != null && activity != null) {
        question = Question(run, id, progress(id))
        activity.startActivity(ask)
      } else {
        // Nobody looks. The file stays for another tap.
        fail(run, PackageInstaller.STATUS_FAILURE_ABORTED)
      }
      return
    }
    question = null
    session = NONE
    if (status == PackageInstaller.STATUS_SUCCESS) return
    val why = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
    Log.w(TAG, "Android didn't install the update: $status, $why")
    val verification = intent.getIntExtra(VERIFICATION, NOT_ASKED)
    nativeEnded(run, status, verification)
  }

  /**
   * Older Androids say nothing if someone doesn't allow Yappr to install apps.
   * So if the app has been in front again for a moment and the installation
   * hasn't gone on, that was a no.
   */
  private val unanswered = Runnable {
    val asked = question ?: return@Runnable
    if (progress(asked.session) > asked.progress) return@Runnable
    question = null
    nativeEnded(asked.run, PackageInstaller.STATUS_FAILURE_ABORTED, NOT_ASKED)
  }

  private fun progress(id: Int) = installer.getSessionInfo(id)?.progress ?: 0f

  private fun abandon(id: Int) {
    if (id == NONE) return
    if (id == session) session = NONE
    try {
      installer.abandonSession(id)
    } catch (_: SecurityException) {
      // It is over already.
    }
  }

  private fun hex(bytes: ByteArray) = bytes.joinToString("") { "%02x".format(it) }

  private object Screens : Application.ActivityLifecycleCallbacks {
    private val main = Handler(Looper.getMainLooper())

    override fun onActivityStarted(activity: Activity) {
      if (activity is MainActivity) screen = activity
    }
    override fun onActivityStopped(activity: Activity) {
      if (screen === activity) screen = null
    }
    override fun onActivityCreated(activity: Activity, state: Bundle?) {}
    override fun onActivityResumed(activity: Activity) {
      if (activity is MainActivity) main.postDelayed(unanswered, MOMENT)
    }
    override fun onActivityPaused(activity: Activity) = main.removeCallbacks(unanswered)
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
    override fun onActivityDestroyed(activity: Activity) {}
  }

  private const val TAG = "yappr"
  private const val NONE = -1
  private const val MOMENT = 3000L
  private const val EXTRA_RUN = "run"
  private const val EXTRA_SESSION = "session"
  /** Android didn't look who made the app. */
  private const val NOT_ASKED = -1
  /** `PackageInstaller.EXTRA_DEVELOPER_VERIFICATION_FAILURE_REASON`, since Android 16. */
  private const val VERIFICATION =
    "android.content.pm.extra.DEVELOPER_VERIFICATION_FAILURE_REASON"
  /** Some versions only read them from a file if asked in the old way as well. */
  @Suppress("DEPRECATION")
  private val SIGNERS = PackageManager.GET_SIGNATURES or
    if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else 0

  @JvmStatic private external fun nativeOpen(dir: String, version: String): Boolean
  @JvmStatic private external fun nativeBegin(): Long
  @JvmStatic private external fun nativeGet(run: Long): String?
  @JvmStatic private external fun nativeAllow(run: Long, installed: String, new: String?): Boolean
  @JvmStatic private external fun nativeQuiet(run: Long): Boolean
  @JvmStatic private external fun nativeEnded(run: Long, status: Int, verification: Int)
  @JvmStatic private external fun nativeCancel()
}

/** Only Android's installer sends something here. */
class UpdateReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) = Updates.hear(intent)
}
