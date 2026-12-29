package vn.deskdive.phone

import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageInstaller
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** A newer app comes from the computer, and only the one the computer described. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], instrumentedPackages = ["vn.deskdive.phone"])
class UpdaterTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val store get() = Store.get(app)
    private val body = ByteArray(200_000) { (it % 251).toByte() }
    private val asked = CopyOnWriteArrayList<String>()
    private val put = CopyOnWriteArrayList<ByteArray>()
    private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    @Volatile private var served = body

    @Before fun start() {
        fresh(); store.pair(CODE)
        MainActivity.showing = null
        app.getSharedPreferences("update", 0).edit().clear().commit()
        app.getSharedPreferences("link", 0).edit().putString("home", "http://127.0.0.1:${server.localPort}").commit()
        File(app.cacheDir, "update.apk").delete()
        Updater.install = { _, f -> put += f.readBytes() }
        thread(isDaemon = true) { while (!server.isClosed) runCatching { server.accept().use { s ->
            val r = s.getInputStream().bufferedReader()
            asked += r.readLine()
            while (r.readLine().isNotEmpty()) Unit
            s.getOutputStream().run { write("HTTP/1.1 200 OK\r\nContent-Length: ${served.size}\r\nConnection: close\r\n\r\n".toByteArray()); write(served); flush() }
        } } }
    }
    @After fun end() { server.close(); MainActivity.showing = null }

    private fun offer(version: String, of: ByteArray = body) = store.apply(J("type" to "pong", "version" to version, "running" to 0, "left" to -1,
        "apk" to J("version" to version, "size" to of.size, "sum" to MessageDigest.getInstance("SHA-256").digest(of).joinToString("") { "%02x".format(it) })))
    private fun wait(what: () -> Boolean) { val end = System.nanoTime() + 5_000_000_000; while (!what() && System.nanoTime() < end) Thread.sleep(10); assertTrue(what()) }
    private fun rest() = Thread.sleep(300)

    @Test fun `a newer app is fetched once and installed`() {
        offer("99.0.0")
        Updater.look(app)
        wait { put.size == 1 }
        assertArrayEquals(body, put[0])
        assertEquals("GET /${store.key!!.topic("home")}/app HTTP/1.1", asked.single())
        rest(); Updater.look(app); rest()
        assertEquals("not again and again when Android refuses it", 1, put.size)
        Updater.look(app, now = true)
        wait { put.size == 2 }
        assertEquals("the file is still here", 1, asked.size)
    }

    @Test fun `the same or an older app is left alone`() {
        for (v in listOf(Updater.version(app), "0.0.1", "")) { offer(v); assertNull(Updater.waiting(app)); Updater.look(app, now = true) }
        store.apply(J("type" to "pong", "version" to "99.0.0"))
        assertNull(Updater.waiting(app))
        rest(); assertTrue(asked.isEmpty() && put.isEmpty())
    }

    @Test fun `another file than the computer described is never installed`() {
        for (bad in listOf(body.copyOf().also { it[5] = 9 }, body + 1, body.copyOf(1000))) {
            served = bad
            offer("99.0.0")
            var why = ""
            Updater.look(app, now = true) { why = it }
            wait { why.isNotEmpty() }
            rest()
            assertTrue(put.isEmpty() && !File(app.cacheDir, "update.apk").exists())
        }
    }

    @Test fun `nothing is replaced under the owner's fingers`() {
        offer("99.0.0")
        MainActivity.showing = ""
        Updater.look(app); rest()
        assertTrue(put.isEmpty())
        MainActivity.showing = null
        Updater.look(app)
        wait { put.size == 1 }
    }

    @Test fun `a question of Android waits as a notification`() {
        val ask = Intent("confirm")
        Updater.heard(app, Intent().putExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_PENDING_USER_ACTION).putExtra(Intent.EXTRA_INTENT, ask))
        val n = app.getSystemService(NotificationManager::class.java).activeNotifications.single { it.id == 3 }.notification
        assertEquals("confirm", shadowOf(n.contentIntent).savedIntent.action)
        MainActivity.showing = ""
        Updater.heard(app, Intent().putExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_PENDING_USER_ACTION).putExtra(Intent.EXTRA_INTENT, ask))
        assertEquals("confirm", shadowOf(app).nextStartedActivity.action)
    }

    /** The real hand-over to Android, as far as it can be run here. */
    @Test fun `the installer gets the whole file`() {
        val f = File(app.cacheDir, "x.apk").apply { writeBytes(body) }
        val hand = Updater::class.java.getDeclaredMethod("hand", android.content.Context::class.java, File::class.java).apply { isAccessible = true }
        hand.invoke(Updater, app, f)
        val s = app.packageManager.packageInstaller.mySessions.single()
        assertEquals("vn.deskdive.phone", s.appPackageName)
    }
}
