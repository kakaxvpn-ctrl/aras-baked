package com.aras.live

import android.Manifest
import android.app.NativeActivity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import com.google.zxing.integration.android.IntentIntegrator
import java.io.File

/**
 * Hosts the Rust UI (libaras.so). Everything here is a thin platform call that Rust invokes over JNI:
 * VPN permission + service, clipboard, share sheet, QR scanner, installed apps. No app logic.
 */
class MainActivity : NativeActivity() {
    private var pending: Intent? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        copyGeoAssets() // before super: the native thread starts inside super.onCreate
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
    }

    /** Xray reads geoip.dat / geosite.dat from filesDir. They are compressed in the APK, so copy by stream (openFd would fail). */
    private fun copyGeoAssets() {
        val updated = try { packageManager.getPackageInfo(packageName, 0).lastUpdateTime } catch (_: Exception) { 0L }
        for (n in arrayOf("geoip.dat", "geosite.dat")) {
            val out = File(filesDir, n)
            if (out.exists() && out.length() > 0 && out.lastModified() >= updated) continue
            try {
                val tmp = File(filesDir, "$n.tmp")
                assets.open(n).use { i -> tmp.outputStream().use { o -> i.copyTo(o) } }
                tmp.renameTo(out)
            } catch (_: Exception) {}
        }
    }

    // ---- called from Rust ----
    fun vpnStart(port: Int, mtu: Int, ipv6: Boolean, apps: String, bypass: Boolean) {
        val i = Intent(this, ArasVpnService::class.java).putExtra("port", port).putExtra("mtu", mtu).putExtra("ipv6", ipv6)
            .putExtra("apps", apps.split(',').filter { it.isNotBlank() }.toTypedArray()).putExtra("bypass", bypass)
        val ask = VpnService.prepare(this)
        if (ask == null) startForegroundService(i) else { pending = i; startActivityForResult(ask, REQ_VPN) }
    }

    fun vpnStop() { startService(Intent(this, ArasVpnService::class.java).setAction(ArasVpnService.ACTION_STOP)) }

    fun clipboard(): String {
        val cm = getSystemService(ClipboardManager::class.java)
        return cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString() ?: ""
    }

    fun copy(text: String) { getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Aras", text)) }

    fun share(text: String) {
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))
    }

    fun scanQr() {
        if (Build.VERSION.SDK_INT >= 23 && checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAM); return
        }
        IntentIntegrator(this).setDesiredBarcodeFormats(IntentIntegrator.QR_CODE).setBeepEnabled(false).setOrientationLocked(true).initiateScan()
    }

    /** "package\tLabel" per line, launchable apps only. */
    fun installedApps(): String {
        val pm = packageManager
        val q = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        return pm.queryIntentActivities(q, 0).map { it.activityInfo.packageName to it.loadLabel(pm).toString() }
            .filter { it.first != packageName }.distinctBy { it.first }.sortedBy { it.second.lowercase() }
            .joinToString("\n") { "${it.first}\t${it.second}" }
    }

    // ---- results ----
    @Deprecated("NativeActivity is not a ComponentActivity")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_VPN) {
            val i = pending; pending = null
            if (resultCode == RESULT_OK && i != null) startForegroundService(i) else Bridge.onVpn(false)
            return
        }
        IntentIntegrator.parseActivityResult(requestCode, resultCode, data)?.contents?.let { Bridge.onQr(it) }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_CAM && grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) scanQr()
    }

    companion object { const val REQ_VPN = 100; const val REQ_CAM = 101 }
}
