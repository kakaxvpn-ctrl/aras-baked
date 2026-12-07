package com.aras.live

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import com.aras.client.TProxyService
import java.io.File

/** Creates the TUN and hands it to hev-socks5-tunnel, which forwards to the Rust-managed Xray core's local SOCKS port. */
class ArasVpnService : VpnService() {
    private var tun: ParcelFileDescriptor? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) { teardown(); stopSelf(); return START_NOT_STICKY }
        startForeground(1, notification())
        val port = intent?.getIntExtra("port", 10808) ?: 10808
        val mtu = intent?.getIntExtra("mtu", 1500) ?: 1500
        val ipv6 = intent?.getBooleanExtra("ipv6", false) ?: false
        val apps = intent?.getStringArrayExtra("apps") ?: emptyArray()
        val bypass = intent?.getBooleanExtra("bypass", false) ?: false
        val ok = try { establish(port, mtu, ipv6, apps, bypass) } catch (e: Exception) { false }
        if (!ok) { teardown(); stopSelf() }
        Bridge.onVpn(ok)
        return START_NOT_STICKY
    }

    private fun establish(port: Int, mtu: Int, ipv6: Boolean, apps: Array<String>, bypass: Boolean): Boolean {
        val b = Builder().setSession("Aras").setMtu(mtu).addAddress("10.10.14.1", 30).addRoute("0.0.0.0", 0)
            .addDnsServer("1.1.1.1").addDnsServer("8.8.8.8")
        if (ipv6) { b.addAddress("fd00:14::1", 126); b.addRoute("::", 0) }
        // Our own process (the core's outbound sockets) must never go through the tunnel it feeds.
        if (apps.isEmpty() || bypass) {
            b.addDisallowedApplication(packageName)
            if (bypass) for (a in apps) try { b.addDisallowedApplication(a) } catch (_: Exception) {}
        } else {
            for (a in apps) if (a != packageName) try { b.addAllowedApplication(a) } catch (_: Exception) {}
        }
        val fd = b.establish() ?: return false
        tun = fd
        val cfg = File(filesDir, "hev.yaml")
        cfg.writeText(
            "tunnel:\n  mtu: $mtu\n  ipv4: 10.10.14.1\n" + (if (ipv6) "  ipv6: 'fd00:14::1'\n" else "") +
            "socks5:\n  port: $port\n  address: 127.0.0.1\n  udp: 'udp'\n" +
            "misc:\n  tcp-read-write-timeout: 300000\n  udp-read-write-timeout: 60000\n  log-level: warn\n"
        )
        return TProxyService.TProxyStartService(cfg.absolutePath, fd.fd)
    }

    private fun teardown() {
        try { TProxyService.TProxyStopService() } catch (_: Throwable) {}
        try { tun?.close() } catch (_: Exception) {}
        tun = null
        stopForeground(STOP_FOREGROUND_REMOVE)
    }

    override fun onRevoke() { teardown(); Bridge.onVpn(false); stopSelf() }
    override fun onDestroy() { teardown(); super.onDestroy() }

    private fun notification(): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) nm.createNotificationChannel(NotificationChannel("vpn", "VPN", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, "vpn").setContentTitle("Aras").setContentText("Connected")
            .setSmallIcon(android.R.drawable.ic_lock_lock).setContentIntent(open).setOngoing(true).build()
    }

    companion object { const val ACTION_STOP = "com.aras.live.STOP" }
}
