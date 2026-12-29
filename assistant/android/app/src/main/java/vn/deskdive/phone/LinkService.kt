package vn.deskdive.phone

import android.app.*
import android.content.*
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import kotlin.concurrent.thread

/** Keeps the link to the relay open, so no Google push account is needed. */
class LinkService : Service() {
    private val store by lazy { Store.get(this) }
    private val notifier by lazy { Notifier(this) }
    private val link by lazy {
        val awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "deskdive:link")
        Link(store, awake.apply { setReferenceCounted(false) }, { runCatching { notifier.flush() }; runCatching { Updater.look(this) } }, { notes().notify(1, sign()) })
    }
    private val network = object : ConnectivityManager.NetworkCallback() {
        private var now: Network? = null
        private var works = false
        override fun onAvailable(n: Network) {
            // The first call only reports the network that is already used.
            if (now == null) link.check() else if (n != now) link.restart()
            now = n
            works = false
        }
        override fun onLost(n: Network) = link.restart()
        override fun onCapabilitiesChanged(n: Network, c: NetworkCapabilities) {
            val ok = c.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
            if (ok && !works) link.check()
            works = ok
        }
        override fun onBlockedStatusChanged(n: Network, blocked: Boolean) { if (!blocked) link.check() }
    }
    private val woke = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) = link.check()
    }

    override fun onBind(i: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        notifier.channels()
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(1, sign(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            else startForeground(1, sign())
        } catch (_: IllegalStateException) { // Android 12+ can forbid it when the system restarts the app in the background
            cut(this)
            return stopSelf()
        }
        notes().cancel(CUT)
        running = this
        link.restart()
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
        val wakes = IntentFilter(Intent.ACTION_SCREEN_ON).apply {
            addAction(Intent.ACTION_USER_PRESENT)
            addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
        }
        registerReceiver(woke, wakes) // only the system can send these
        checkIn(this, CHECK_EVERY)
    }

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (running != this) return START_NOT_STICKY
        when (i?.action) {
            "again" -> link.restart() // paired with a new code
            "remind" -> thread { store.remind(); notifier.flush(quiet = true) }
            else -> link.check()
        }
        return START_STICKY
    }

    /** Some phones stop the service together with the swiped away app. */
    override fun onTaskRemoved(i: Intent?) = checkIn(this, 5_000)

    override fun onDestroy() {
        if (running == this) {
            running = null
            getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
            unregisterReceiver(woke)
            link.stop()
            // Written by the state change above, after the system took the service's own notification away.
            notes().cancel(1)
        }
        super.onDestroy()
    }

    private fun notes() = getSystemService(NotificationManager::class.java)

    private fun sign() = NotificationCompat.Builder(this, "link").setSmallIcon(R.drawable.mark).setOngoing(true)
        .setContentTitle(if (store.online) "Đang nghe máy tính" else "Mất kết nối, đang nối lại")
        .setContentIntent(app(this)).build()

    companion object {
        private const val CUT = 2
        private const val CHECK_EVERY = 10 * 60_000L
        @Volatile private var running: LinkService? = null

        fun start(c: Context, again: Boolean = false) = start(c, if (again) "again" else null)

        private fun start(c: Context, action: String?) {
            if (Store.get(c).key == null) return
            try {
                c.startForegroundService(Intent(c, LinkService::class.java).setAction(action))
            } catch (_: IllegalStateException) {
                cut(c)
            }
        }

        /**
         * A sleeping phone gets no word when its connection dies, and some phones kill the app. This alarm finds both within
         * about ten minutes and costs no relay message.
         */
        private fun checkIn(c: Context, ms: Long) = c.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(
            AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + ms,
            PendingIntent.getBroadcast(c, 0, Intent(c, BootReceiver::class.java).setAction(CHECK), PendingIntent.FLAG_IMMUTABLE),
        )

        const val CHECK = "vn.deskdive.phone.CHECK"

        /** The alarm, a finished phone start or an app update. */
        fun wake(c: Context, fresh: Boolean) {
            val s = running
            if (s != null && !fresh) s.link.check() else start(c, if (fresh) "remind" else null)
            if (Store.get(c).key != null) checkIn(c, CHECK_EVERY)
        }

        private fun app(c: Context) = PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)

        /** The system will not let the link start in the background, and the owner must know that nothing arrives. */
        private fun cut(c: Context) {
            Notifier(c).channels()
            c.getSystemService(NotificationManager::class.java).notify(CUT, NotificationCompat.Builder(c, "ask").setSmallIcon(R.drawable.mark)
                .setContentTitle("DeskDive đang ngắt kết nối").setContentText("Điện thoại đã chặn chạy nền. Chạm để nối lại.")
                .setOnlyAlertOnce(true).setAutoCancel(true).setContentIntent(app(c)).build())
        }
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = when (i.action) {
        Intent.ACTION_BOOT_COMPLETED -> LinkService.wake(c, true)
        Intent.ACTION_MY_PACKAGE_REPLACED -> { LinkService.wake(c, true); Updater.done(c) }
        LinkService.CHECK -> LinkService.wake(c, false)
        else -> Unit
    }
}
