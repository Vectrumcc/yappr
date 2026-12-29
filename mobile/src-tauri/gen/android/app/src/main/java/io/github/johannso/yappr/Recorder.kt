package io.github.johannso.yappr

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder

/** The microphone, a tenth of a second at a time. One for each recording. */
class Recorder(private val id: Long) {
  @Volatile private var running = false
  private var finish = false
  private var finished = false

  /** False if the microphone can't be had, for example during a call. */
  @SuppressLint("MissingPermission")
  fun start(): Boolean {
    pretended()?.let { speech ->
      running = true
      Thread({ play(speech) }, "yappr-mic").start()
      return true
    }
    val smallest = AudioRecord.getMinBufferSize(
      RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT,
    )
    if (smallest <= 0) return false
    val record = try {
      AudioRecord(
        MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE,
        AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT,
        maxOf(smallest, FRAME * 2 * 4),
      )
    } catch (_: Exception) {
      return false
    }
    try {
      if (record.state == AudioRecord.STATE_INITIALIZED) record.startRecording()
    } catch (_: Exception) {
      // Looked at below.
    }
    if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
      record.release()
      return false
    }
    running = true
    Thread({ pump(record) }, "yappr-mic").start()
    return true
  }

  /** Closes the microphone. With [send], what was heard becomes text. */
  fun stop(send: Boolean) {
    synchronized(this) {
      if (finished) {
        // The microphone gave out before. What it did hear still counts.
        if (send) Phone.stop(id)
        return
      }
      finish = send
      running = false
    }
  }

  private fun pump(record: AudioRecord) {
    val samples = ShortArray(FRAME)
    while (running) {
      val read = record.read(samples, 0, FRAME)
      if (read <= 0) break
      val bytes = ByteArray(read * 2)
      for (i in 0 until read) {
        val sample = samples[i].toInt()
        bytes[i * 2] = sample.toByte()
        bytes[i * 2 + 1] = (sample shr 8).toByte()
      }
      Phone.audio(id, bytes)
    }
    try {
      record.stop()
    } catch (_: Exception) {
    }
    record.release()
    end()
  }

  private fun end() {
    synchronized(this) {
      finished = true
      // After the last sound, so that all of it is there.
      if (finish) Phone.stop(id)
    }
  }

  /** For emulators, whose microphone hears nothing. Only in debug builds. */
  private fun pretended(): ByteArray? {
    if (!BuildConfig.DEBUG) return null
    return Phone.pretendedSpeech()?.takeIf { it.exists() }?.readBytes()
  }

  /** As fast as someone would say it, and then silence. */
  private fun play(speech: ByteArray) {
    var at = 0
    while (running) {
      Thread.sleep(100)
      val end = minOf(at + FRAME * 2, speech.size)
      Phone.audio(id, speech.copyOfRange(at, end).copyOf(FRAME * 2))
      at = end
    }
    end()
  }

  private companion object {
    const val RATE = 16000
    const val FRAME = RATE / 10
  }
}
