package vn.deskdive.phone

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * Takes a newer app from the computer. What the file must be comes inside the encryption, so nothing on the way can put
 * another one in its place, and Android itself takes only one that is signed like this app.
 */
internal object Updater {
    class New(val version: String, val size: Long, val sum: String)

    private const val NOTE = 3
    /** After Android refused it, and after it could not be fetched. */
    private const val AGAIN = 6 * 3600_000L
    private const val SOON = 10 * 60_000L
    private const val FETCH = "fetch"
    private const val MOST = 60_000_000L
    private val busy = AtomicBoolean()
    /** Replaced in tests: there is no installer. */
    internal var install: (Context, File) -> Unit = ::hand

    private fun own(c: Context) = c.getSharedPreferences("update", Context.MODE_PRIVATE)
    fun version(c: Context): String = c.packageManager.getPackageInfo(c.packageName, 0).versionName ?: "0"

    /** The newer app that waits on the computer, null when this one is as new. */
    fun waiting(c: Context): New? {
        val j = runCatching { JSONObject(Store.get(c).app) }.getOrNull() ?: return null
        return New(j.optString("version"), j.optLong("size"), j.optString("sum")).takeIf { it.sum.length == 64 && it.size in 1..MOST && older(version(c), it.version) }
    }

    /** Cheap. Fetches a newer app and installs it once nobody looks at this one. `now`: the owner asked for it. */
    fun look(c: Context, now: Boolean = false, failed: (String) -> Unit = {}) {
        val new = waiting(c) ?: return
        fun lately(name: String, ms: Long) = own(c).getLong(name, -1).let { it >= 0 && System.currentTimeMillis() - it in 0..ms }
        if (!now && (MainActivity.showing != null || lately(new.sum, AGAIN) || lately(FETCH, SOON))) return
        if (!busy.compareAndSet(false, true)) return
        thread(name = "update") {
            try {
                own(c).edit().putLong(FETCH, System.currentTimeMillis()).apply()
                val f = fetch(c, new)
                own(c).edit().remove(FETCH).apply()
                // Opened meanwhile: it is installed when the owner leaves.
                if (!now && MainActivity.showing != null) return@thread
                own(c).edit().clear().putLong(new.sum, System.currentTimeMillis()).apply()
                install(c, f)
            } catch (e: Exception) {
                failed(if (e is Wrong) "File cập nhật tải về không đúng, tôi không cài." else "Chưa tải được bản mới. Máy tính cần đang bật và có mạng.")
            } finally {
                busy.set(false)
            }
        }
    }

    private class Wrong : IOException()

    internal fun fetch(c: Context, new: New): File {
        val f = File(c.cacheDir, "update.apk")
        if (f.length() == new.size && sum(f) == new.sum) return f
        val store = Store.get(c)
        val key = store.key ?: throw IOException()
        if (store.home.isEmpty()) throw IOException()
        val http = URL("${store.home}/${key.topic("home")}/app").openConnection() as HttpURLConnection
        try {
            http.connectTimeout = 10_000
            http.readTimeout = 30_000
            http.instanceFollowRedirects = false
            if (http.responseCode != 200) throw IOException()
            f.outputStream().use { out ->
                val part = ByteArray(64 * 1024)
                var all = 0L
                http.inputStream.use { while (true) { val n = it.read(part); if (n < 0) break; all += n; if (all > new.size) throw Wrong(); out.write(part, 0, n) } }
            }
            if (f.length() < new.size) throw IOException()
            if (sum(f) != new.sum) throw Wrong()
            return f
        } catch (e: Exception) {
            f.delete()
            throw e
        } finally {
            http.disconnect()
        }
    }

    private fun sum(f: File): String {
        val d = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { val part = ByteArray(64 * 1024); while (true) { val n = it.read(part); if (n < 0) break; d.update(part, 0, n) } }
        return d.digest().joinToString("") { "%02x".format(it) }
    }

    private fun hand(c: Context, f: File) {
        val all = c.packageManager.packageInstaller
        val how = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(c.packageName)
            setSize(f.length())
            // From Android 12 an app may renew itself without a question, once the owner lets it install at all.
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = all.createSession(how)
        try {
            all.openSession(id).use { s ->
                s.openWrite("app", 0, f.length()).use { out -> f.inputStream().use { it.copyTo(out) }; s.fsync(out) }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                s.commit(PendingIntent.getBroadcast(c, id, Intent(c, UpdateReceiver::class.java), flags).intentSender)
            }
        } catch (e: Exception) {
            runCatching { all.abandonSession(id) }
            throw e
        }
    }

    private fun note(c: Context, channel: String, title: String, text: String, open: Intent) {
        Notifier(c).channels()
        c.getSystemService(NotificationManager::class.java).notify(NOTE, NotificationCompat.Builder(c, channel).setSmallIcon(R.drawable.mark)
            .setContentTitle(title).setContentText(text).setAutoCancel(true).setOnlyAlertOnce(true)
            .setContentIntent(PendingIntent.getActivity(c, NOTE, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build())
    }

    /** What Android says about it. */
    fun heard(c: Context, i: Intent) {
        val app = Intent(c, MainActivity::class.java)
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION") val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (MainActivity.showing != null) runCatching { c.startActivity(ask) }.onSuccess { return }
                note(c, "ask", "Có bản DeskDive mới", "Chạm để cài đè, không mất dữ liệu.", ask)
            }
            PackageInstaller.STATUS_SUCCESS -> Unit
            PackageInstaller.STATUS_FAILURE_ABORTED -> Unit // the owner said no
            else -> note(c, "info", "Chưa cập nhật được DeskDive", i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)?.take(120) ?: "Tôi sẽ thử lại sau.", app)
        }
    }

    fun done(c: Context) {
        File(c.cacheDir, "update.apk").delete()
        if (Store.get(c).key != null) note(c, "info", "DeskDive đã lên bản ${version(c)}", "Không cần ghép lại.", Intent(c, MainActivity::class.java))
    }
}

class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = Updater.heard(c, i)
}
