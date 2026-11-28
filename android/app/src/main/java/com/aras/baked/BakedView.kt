package com.aras.baked

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Region
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.widget.Toast
import org.json.JSONObject
import java.util.Locale
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Plays an app that was rendered offline (liquid-rust "baker") instead of running a GPU shader.
 *
 *  - rest             -> one baked frame
 *  - scroll (Servers) -> frame index = scroll offset ("scrubbing")
 *  - transitions      -> baked sequences (connect, menu morphs), played by time
 *  - tab swipe        -> slide between two baked frames
 *  - theme / Reduce Transparency -> four complete baked "variants" (dark, dark_rt, light, light_rt), cross-faded
 *  - selected server, Tools toggles, Reduce Motion -> small transparent "sprites" drawn over the frames
 *  - timer / speeds   -> drawn live over the frames (the "label layer")
 *  - a hidden hit layer (rects from manifest.json) turns touches into actions
 *
 * Everything is plain android.* APIs: no AndroidX, no Compose.
 */
class BakedView(context: Context) : View(context) {

    // ---------------------------------------------------------------- manifest
    private class Seq(val n: Int, val fps: Float)
    private class Live(val x: Float, val y: Float, val w: Float, val size: Float, val center: Boolean, val color: Int)
    private class Row(val act: String, val y: Float, val h: Float)
    private class Layer(val seq: String, val i: Int, val dx: Float)
    private class Frames(val layers: List<Layer>, val live: Boolean)

    private val seqs = HashMap<String, Seq>()
    private val hits = HashMap<String, FloatArray>()
    private val rows = HashMap<String, List<Row>>()
    private var menuItems = listOf<String>()
    private var menuX = 136f
    private var menuY = 119f
    private var menuW = 250f
    private var menuItemH = 48f
    private var menuPad = 8f
    private var listTop = 118f
    private var listBottom = 716f
    private var designW = 402f
    private var designH = 874f
    private var stepPt = 1f
    private var maxScrollPt = 308f
    private lateinit var liveTimer: Live
    private lateinit var liveDown: Live
    private lateinit var liveUp: Live
    private var inkDark = Color.WHITE
    private var inkLight = Color.BLACK

    // ---------------------------------------------------------------- state
    private enum class Conn { OFF, STARTING, CONNECTING, TO_ON, ON, TO_OFF, CANCEL }

    private class Play(val seq: String, val start: Long, val loop: Boolean, val onDone: (() -> Unit)?)
    private class TabAnim(val from: Int, val to: Int, val fromScroll: Float, val start: Long)

    private var conn = Conn.OFF
    private var tab = 0
    private var scrollPt = 0f
    private var menu = 0 // 0 closed, 1 opening, 2 open, 3 closing
    private var play: Play? = null
    private var tabAnim: TabAnim? = null
    private var connectedAt = 0L
    private var flingV = 0f // pt / s
    private var lastFlingNs = 0L

    // settings the user can change (kept across launches)
    private var dark = true
    private var rt = false
    private var rm = false
    private var selected = 0
    private val toolsOn = booleanArrayOf(false, false, true, false) // as baked
    private var fadeFrom: String? = null
    private var fadeStart = 0L

    private val tabNames = arrayOf("connect", "servers", "tools", "settings")
    private val handler = Handler(Looper.getMainLooper())
    private val handshake = Runnable { onHandshake() }
    private val prefs = context.getSharedPreferences("aras_baked", Context.MODE_PRIVATE)

    // ---------------------------------------------------------------- frames
    private val argb = Runtime.getRuntime().maxMemory() >= 300L * 1024 * 1024
    private val cache = object : LruCache<String, Bitmap>((Runtime.getRuntime().maxMemory() * 0.45).toInt()) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }
    private val io = Executors.newFixedThreadPool(2)
    private val pending = HashSet<String>()
    private val lastByVariant = HashMap<String, Bitmap>()
    private val sprites = HashMap<String, Bitmap?>()
    private var misses = 0

    // ---------------------------------------------------------------- paints
    private val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val hudPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.argb(150, 255, 255, 255) }
    private val dst = RectF()
    private var needFrame = false
    private var drawMs = 0f

    // ---------------------------------------------------------------- touch
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var tracker: VelocityTracker? = null
    private var downX = 0f
    private var downY = 0f
    private var lastY = 0f
    private var dragging = false
    private var vertical = false

    init {
        setBackgroundColor(Color.BLACK)
        val m = JSONObject(context.assets.open("manifest.json").bufferedReader().use { it.readText() })
        designW = m.getDouble("w").toFloat()
        designH = m.getDouble("h").toFloat()
        val s = m.getJSONObject("seqs")
        for (k in s.keys()) {
            val o = s.getJSONObject(k)
            seqs[k] = Seq(o.getInt("n"), o.getDouble("fps").toFloat())
        }
        val sv = m.getJSONObject("servers")
        stepPt = sv.getDouble("step_pt").toFloat()
        maxScrollPt = sv.getDouble("max_scroll_pt").toFloat()
        val h = m.getJSONObject("hits")
        for (k in h.keys()) {
            val a = h.getJSONArray(k)
            hits[k] = floatArrayOf(a.getDouble(0).toFloat(), a.getDouble(1).toFloat(), a.getDouble(2).toFloat(), a.getDouble(3).toFloat())
        }
        val r = m.getJSONObject("rows")
        for (k in r.keys()) {
            val a = r.getJSONArray(k)
            rows[k] = List(a.length()) {
                val e = a.getJSONArray(it)
                Row(e.getString(0), e.getDouble(1).toFloat(), e.getDouble(2).toFloat())
            }
        }
        val mn = m.getJSONObject("menu")
        menuX = mn.getDouble("x").toFloat(); menuY = mn.getDouble("y").toFloat(); menuW = mn.getDouble("w").toFloat()
        menuItemH = mn.getDouble("item_h").toFloat(); menuPad = mn.getDouble("pad").toFloat()
        mn.getJSONArray("items").let { a -> menuItems = List(a.length()) { a.getString(it) } }
        m.getJSONArray("list_clip").let { listTop = it.getDouble(0).toFloat(); listBottom = it.getDouble(1).toFloat() }
        val ink = m.getJSONObject("ink")
        inkDark = Color.parseColor(ink.getString("dark"))
        inkLight = Color.parseColor(ink.getString("light"))
        val l = m.getJSONObject("live")
        liveTimer = parseLive(l.getJSONObject("timer"))
        liveDown = parseLive(l.getJSONObject("download"))
        liveUp = parseLive(l.getJSONObject("upload"))
        textPaint.typeface = Typeface.createFromAsset(context.assets, "fonts/Inter-SemiBold.ttf")
        load()
        for (name in listOf("off", "tools", "settings")) request(name, 0)
        request("servers", 0)
    }

    private fun parseLive(o: JSONObject) = Live(
        o.getDouble("x").toFloat(), o.getDouble("y").toFloat(), o.getDouble("w").toFloat(),
        o.getDouble("size").toFloat(), o.getString("align") == "center", Color.parseColor(o.getString("color")),
    )

    // ================================================================ settings
    private fun load() {
        try {
            dark = prefs.getBoolean("dark", true)
            rt = prefs.getBoolean("rt", false)
            rm = prefs.getBoolean("rm", false)
            selected = prefs.getInt("sel", 0).coerceIn(0, 11)
            val mask = prefs.getInt("tools", 0b0100)
            for (i in toolsOn.indices) toolsOn[i] = mask shr i and 1 == 1
        } catch (e: Exception) {
        }
    }

    private fun save() {
        try {
            var mask = 0
            for (i in toolsOn.indices) if (toolsOn[i]) mask = mask or (1 shl i)
            prefs.edit().putBoolean("dark", dark).putBoolean("rt", rt).putBoolean("rm", rm).putInt("sel", selected).putInt("tools", mask).apply()
        } catch (e: Exception) {
        }
    }

    private fun variant() = (if (dark) "dark" else "light") + (if (rt) "_rt" else "")

    private fun setLook(d: Boolean, r: Boolean) {
        if (d == dark && r == rt) return
        fadeFrom = variant()
        fadeStart = System.nanoTime()
        dark = d
        rt = r
        save()
        postInvalidateOnAnimation()
    }

    // ================================================================ frame loading
    private fun key(variant: String, seq: String, i: Int) = "$variant/$seq/${i.toString().padStart(4, '0')}"

    private fun request(seq: String, i: Int, variant: String = variant()) {
        val k = key(variant, seq, i)
        if (cache.get(k) != null) return
        synchronized(pending) { if (!pending.add(k)) return }
        io.execute {
            try {
                val opts = BitmapFactory.Options().apply { inPreferredConfig = if (argb) Bitmap.Config.ARGB_8888 else Bitmap.Config.RGB_565 }
                val bmp = context.assets.open("frames/$k.jpg").use { BitmapFactory.decodeStream(it, null, opts) }
                if (bmp != null) cache.put(k, bmp)
            } catch (e: Exception) {
            } finally {
                synchronized(pending) { pending.remove(k) }
                postInvalidateOnAnimation()
            }
        }
    }

    private fun bitmap(variant: String, seq: String, i: Int): Bitmap? {
        val b = cache.get(key(variant, seq, i))
        if (b == null) {
            misses++
            request(seq, i, variant)
        }
        return b
    }

    private fun sprite(variant: String, name: String): Bitmap? {
        val k = "$variant/sprites/$name"
        if (sprites.containsKey(k)) return sprites[k]
        val b = try {
            context.assets.open("frames/$k.png").use { BitmapFactory.decodeStream(it) }
        } catch (e: Exception) {
            null
        }
        sprites[k] = b
        return b
    }

    // ================================================================ geometry
    private fun scale() = min(width / designW, height / designH)
    private fun ox() = (width - designW * scale()) / 2f
    private fun oy() = (height - designH * scale()) / 2f

    // ================================================================ actions
    private fun startPlay(seq: String, loop: Boolean = false, onDone: (() -> Unit)? = null) {
        if (rm && !loop) { // Reduce Motion: jump straight to the end of the transition
            play = null
            onDone?.invoke()
            postInvalidateOnAnimation()
            return
        }
        val n = seqs[seq]?.n ?: 0
        for (i in 0 until min(n, 10)) request(seq, i)
        play = Play(seq, System.nanoTime(), loop, onDone)
        postInvalidateOnAnimation()
    }

    private fun onConnectTap() {
        when (conn) {
            Conn.OFF -> {
                conn = Conn.STARTING
                startPlay("connect_start") {
                    conn = Conn.CONNECTING
                    startPlay("connecting", loop = true)
                }
                // Stand-in for the core: "connected" after 1.6 s. Replace with the real Xray callback.
                handler.postDelayed(handshake, 1600)
            }
            Conn.STARTING, Conn.CONNECTING -> {
                handler.removeCallbacks(handshake)
                conn = Conn.CANCEL
                startPlay("cancel") { conn = Conn.OFF }
            }
            Conn.ON -> {
                conn = Conn.TO_OFF
                startPlay("to_off") { conn = Conn.OFF }
            }
            else -> Unit
        }
    }

    private fun onHandshake() {
        if (conn != Conn.CONNECTING && conn != Conn.STARTING) return
        connectedAt = System.nanoTime()
        if (tab == 0 && menu == 0 && tabAnim == null) {
            conn = Conn.TO_ON
            startPlay("to_on") { conn = Conn.ON }
        } else {
            conn = Conn.ON
            play = null
        }
        postInvalidateOnAnimation()
    }

    /** Name used by the menu morph sequences of the current tab. */
    private fun menuName() = if (tab == 0 && conn == Conn.ON) "connect_on" else tabNames[tab]

    private fun menuAllowed(): Boolean {
        if (play != null || tabAnim != null || menu != 0) return false
        return when (tab) {
            0 -> conn == Conn.OFF || conn == Conn.ON
            1 -> scrollPt <= 1.5f
            else -> true
        }
    }

    private fun openMenu() {
        if (!menuAllowed()) return
        menu = 1
        startPlay("menu_open_${menuName()}") { menu = 2 }
    }

    private fun closeMenu() {
        if (menu != 2) return
        menu = 3
        startPlay("menu_close_${menuName()}") { menu = 0 }
    }

    private fun switchTab(to: Int) {
        if (to < 0 || to > 3 || to == tab || menu != 0 || tabAnim != null) return
        if (conn != Conn.OFF && conn != Conn.ON && conn != Conn.CONNECTING) return
        val from = tab
        if (from == 0 && conn == Conn.CONNECTING) play = null // pause the loop while away
        tabAnim = TabAnim(from, to, scrollPt, System.nanoTime())
        tab = to
        scrollPt = 0f
        flingV = 0f
        if (to == 0 && conn == Conn.CONNECTING) startPlay("connecting", loop = true)
        postInvalidateOnAnimation()
    }

    private fun contains(r: FloatArray?, x: Float, y: Float) =
        r != null && x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]

    /** Scroll position the Servers frame on screen actually shows. */
    private fun shownScroll() = (scrollPt / stepPt).roundToInt() * stepPt

    private fun tapRow(x: Float, y: Float) {
        if (x < 16f || x > 386f || y < listTop || y > listBottom) return
        val key = tabNames[tab]
        val off = if (tab == 1) shownScroll() else 0f
        val row = rows[key]?.firstOrNull { y + off >= it.y && y + off < it.y + it.h } ?: return
        val a = row.act
        when {
            a.startsWith("select:") -> selected = a.substring(7).toInt()
            a.startsWith("tool:") -> { val k = a.substring(5).toInt(); toolsOn[k] = !toolsOn[k] }
            a == "dark" -> { setLook(!dark, rt); return }
            a == "rt" -> { setLook(dark, !rt); return }
            a == "rm" -> rm = !rm
            else -> return
        }
        save()
        postInvalidateOnAnimation()
    }

    private fun tapMenu(x: Float, y: Float) {
        val i = ((y - menuY - menuPad) / menuItemH).toInt()
        if (x >= menuX && x <= menuX + menuW && y >= menuY + menuPad && i in menuItems.indices) {
            // These need the real app behind them (clipboard, QR scanner, latency test, ...).
            Toast.makeText(context, menuItems[i], Toast.LENGTH_SHORT).show()
        }
        closeMenu()
    }

    private fun handleTap(px: Float, py: Float) {
        val s = scale()
        val x = (px - ox()) / s
        val y = (py - oy()) / s
        if (menu == 2) { tapMenu(x, y); return }
        if (menu != 0 || tabAnim != null) return
        when {
            contains(hits["more"], x, y) -> openMenu()
            contains(hits["tabbar"], x, y) -> {
                val r = hits["tabbar"]!!
                switchTab(((x - r[0]) / (r[2] / 4f)).toInt().coerceIn(0, 3)) // LTR: first tab on the left
            }
            tab == 0 && contains(hits["connect"], x, y) -> onConnectTap()
            tab == 0 && contains(hits["server_card"], x, y) -> switchTab(1)
            tab != 0 && play == null -> tapRow(x, y)
        }
    }

    // ================================================================ which frame
    private fun restFrame(t: Int, scroll: Float): Layer {
        if (menu == 2) {
            val n = "menu_open_${menuName()}"
            return Layer(n, seqs[n]!!.n - 1, 0f)
        }
        return when (t) {
            0 -> when (conn) {
                Conn.ON -> Layer("on", 0, 0f)
                Conn.CONNECTING -> Layer("connecting", 0, 0f)
                Conn.TO_ON -> Layer("to_on", seqs["to_on"]!!.n - 1, 0f)
                else -> Layer("off", 0, 0f)
            }
            1 -> Layer("servers", (scroll / stepPt).roundToInt().coerceIn(0, seqs["servers"]!!.n - 1), 0f)
            2 -> Layer("tools", 0, 0f)
            else -> Layer("settings", 0, 0f)
        }
    }

    private fun currentFrame(now: Long): Layer {
        val p = play
        if (p != null) {
            val sq = seqs[p.seq]!!
            val f = ((now - p.start) / 1e9 * sq.fps).toInt()
            if (p.loop) {
                needFrame = true
                for (d in 1..8) request(p.seq, (f + d) % sq.n)
                return Layer(p.seq, f % sq.n, 0f)
            }
            if (f >= sq.n) {
                play = null
                p.onDone?.invoke()
                return currentFrame(now)
            }
            needFrame = true
            for (d in 1..8) if (f + d < sq.n) request(p.seq, f + d)
            return Layer(p.seq, f, 0f)
        }
        return restFrame(tab, scrollPt)
    }

    private fun frames(now: Long): Frames {
        val anim = tabAnim
        if (anim != null) {
            val p = ((now - anim.start) / 1e9f / (if (rm) 0.001f else 0.24f)).coerceIn(0f, 1f)
            val e = 1f - (1f - p) * (1f - p) * (1f - p)
            val dir = if (anim.to > anim.from) 1f else -1f
            val w = designW * scale()
            val a = restFrame(anim.from, anim.fromScroll)
            val b = restFrame(anim.to, 0f)
            if (p >= 1f) tabAnim = null else needFrame = true
            return Frames(listOf(Layer(a.seq, a.i, -dir * e * w), Layer(b.seq, b.i, dir * (1f - e) * w)), false)
        }
        return Frames(listOf(currentFrame(now)), tab == 0 && menu == 0 && (conn == Conn.ON || conn == Conn.TO_ON))
    }

    // ================================================================ drawing
    private fun pageOf(seq: String): Int {
        val name = seq.removePrefix("menu_open_").removePrefix("menu_close_")
        return when (name) {
            "servers" -> 1
            "tools" -> 2
            "settings" -> 3
            else -> 0
        }
    }

    private fun blit(c: Canvas, b: Bitmap, x: Float, y: Float, w: Float, h: Float, dx: Float) {
        val s = scale()
        dst.set(ox() + dx + x * s, oy() + y * s, ox() + dx + (x + w) * s, oy() + (y + h) * s)
        c.drawBitmap(b, null, dst, bitmapPaint)
    }

    private fun drawBitmapFrame(c: Canvas, variant: String, seq: String, i: Int, dx: Float) {
        var b = bitmap(variant, seq, i)
        if (b == null && seq == "servers") { // fast scrolling: the nearest decoded frame looks identical (1 pt apart)
            for (d in 1..12) {
                b = cache.get(key(variant, seq, i - d)) ?: cache.get(key(variant, seq, i + d))
                if (b != null) break
            }
        }
        if (b != null) lastByVariant[variant] = b else b = lastByVariant[variant]
        if (b == null) return
        val s = scale()
        dst.set(ox() + dx, oy(), ox() + dx + designW * s, oy() + designH * s)
        c.drawBitmap(b, null, dst, bitmapPaint)
        if (seq == "servers") { // keep the neighbours of the scrub position warm
            val n = seqs["servers"]!!.n
            for (d in -6..6) if (i + d in 0 until n) request("servers", i + d, variant)
        }
    }

    /** Selected server, toggles, ...: whatever differs from what was baked into the frame. */
    private fun drawSprites(c: Canvas, variant: String, seq: String, i: Int, dx: Float) {
        val page = pageOf(seq)
        val menuSeq = seq.startsWith("menu_")
        val s = scale()
        c.save()
        if (page != 0) c.clipRect(ox() + dx, oy() + listTop * s, ox() + dx + designW * s, oy() + listBottom * s)
        if (menuSeq) { // keep the sprites off the open menu panel
            val h = menuItemH * menuItems.size + menuPad * 2
            c.clipRect(ox() + dx + menuX * s, oy() + menuY * s, ox() + dx + (menuX + menuW) * s, oy() + (menuY + h) * s, Region.Op.DIFFERENCE)
        }
        when (page) {
            0 -> sprite(variant, "card_$selected")?.let { blit(c, it, 16f, 520f, 370f, 76f, dx) }
            1 -> if (seq == "servers" || menuSeq) {
                val off = if (seq == "servers") i * stepPt else 0f
                rows["servers"]?.firstOrNull { it.act == "select:$selected" }?.let { r ->
                    sprite(variant, "row_$selected")?.let { blit(c, it, 16f, r.y - off, 370f, r.h, dx) }
                }
            }
            2 -> rows["tools"]?.forEach { r ->
                if (r.act.startsWith("tool:")) {
                    val k = r.act.substring(5).toInt()
                    sprite(variant, "tool_${k}_${if (toolsOn[k]) "on" else "off"}")?.let { blit(c, it, 16f, r.y, 370f, r.h, dx) }
                }
            }
            3 -> rows["settings"]?.firstOrNull { it.act == "rm" }?.let { r ->
                sprite(variant, "rm_${if (rm) "on" else "off"}")?.let { blit(c, it, 16f, r.y, 370f, r.h, dx) }
            }
        }
        c.restore()
    }

    private fun drawLayers(c: Canvas, variant: String, f: Frames) {
        for (l in f.layers) {
            drawBitmapFrame(c, variant, l.seq, l.i, l.dx)
            drawSprites(c, variant, l.seq, l.i, l.dx)
        }
    }

    private fun advanceFling(now: Long) {
        if (flingV == 0f) { lastFlingNs = now; return }
        val dt = min(0.05f, (now - lastFlingNs) / 1e9f)
        lastFlingNs = now
        scrollPt = (scrollPt + flingV * dt).coerceIn(0f, maxScrollPt)
        flingV *= exp(-dt * 3.5f)
        if (abs(flingV) < 8f || scrollPt <= 0f || scrollPt >= maxScrollPt) flingV = 0f else needFrame = true
    }

    override fun onDraw(c: Canvas) {
        val t0 = System.nanoTime()
        needFrame = false
        c.drawColor(Color.BLACK)
        if (tab == 1) advanceFling(t0)
        val f = frames(t0)
        val from = fadeFrom
        val p = if (from == null) 1f else ((t0 - fadeStart) / 1e9f / (if (rm) 0.001f else 0.28f)).coerceIn(0f, 1f)
        if (from != null && p < 1f) {
            drawLayers(c, from, f)
            val saved = c.saveLayerAlpha(0f, 0f, width.toFloat(), height.toFloat(), (p * 255).toInt())
            drawLayers(c, variant(), f)
            c.restoreToCount(saved)
            needFrame = true
        } else {
            fadeFrom = null
            drawLayers(c, variant(), f)
        }
        if (f.live) drawLive(c, t0)
        drawMs = drawMs * 0.9f + (System.nanoTime() - t0) / 1e6f * 0.1f
        hudPaint.textSize = 11f * resources.displayMetrics.density
        c.drawText(String.format(Locale.US, "draw %.1f ms  miss %d  cache %d MB  %s", drawMs, misses, cache.size() / (1024 * 1024), variant()), 8f, 14f * resources.displayMetrics.density, hudPaint)
        if (needFrame) postInvalidateOnAnimation()
        else if (conn == Conn.ON && tab == 0) postInvalidateDelayed(250)
    }

    private fun drawLive(c: Canvas, now: Long) {
        val t = (now - connectedAt) / 1e9f
        val secs = 754 + t.toInt()
        val ink = if (dark) inkDark else inkLight
        text(c, liveTimer, String.format(Locale.US, "%02d:%02d:%02d", secs / 3600, secs / 60 % 60, secs % 60), liveTimer.color)
        text(c, liveDown, String.format(Locale.US, "%.1f MB/s", 12.4f + 3.1f * sin(t * 0.9f)), ink)
        text(c, liveUp, String.format(Locale.US, "%.1f MB/s", 1.8f + 0.6f * cos(t * 1.3f)), ink)
    }

    private fun text(c: Canvas, l: Live, s: String, color: Int) {
        val sc = scale()
        textPaint.color = color
        textPaint.textSize = l.size * sc
        val fm = textPaint.fontMetrics
        val base = oy() + l.y * sc - (fm.ascent + fm.descent) / 2f
        if (l.center) {
            textPaint.textAlign = Paint.Align.CENTER
            c.drawText(s, ox() + (l.x + l.w / 2f) * sc, base, textPaint)
        } else {
            textPaint.textAlign = Paint.Align.LEFT
            c.drawText(s, ox() + l.x * sc, base, textPaint)
        }
    }

    // ================================================================ touch
    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                tracker?.recycle()
                tracker = VelocityTracker.obtain()
                tracker?.addMovement(e)
                downX = e.x; downY = e.y; lastY = e.y
                dragging = false
                flingV = 0f
            }
            MotionEvent.ACTION_MOVE -> {
                tracker?.addMovement(e)
                val dx = e.x - downX
                val dy = e.y - downY
                if (!dragging && (abs(dx) > slop || abs(dy) > slop)) {
                    dragging = true
                    vertical = abs(dy) >= abs(dx)
                }
                if (dragging && vertical && tab == 1 && menu == 0 && play == null && tabAnim == null) {
                    scrollPt = (scrollPt - (e.y - lastY) / scale()).coerceIn(0f, maxScrollPt)
                    invalidate()
                }
                lastY = e.y
            }
            MotionEvent.ACTION_UP -> {
                tracker?.addMovement(e)
                if (!dragging) {
                    handleTap(e.x, e.y)
                } else {
                    tracker?.computeCurrentVelocity(1000)
                    val vx = tracker?.xVelocity ?: 0f
                    val vy = tracker?.yVelocity ?: 0f
                    val dx = e.x - downX
                    if (!vertical) {
                        if (abs(dx) > width * 0.2f || abs(vx) > 1200f) switchTab(if (dx < 0) tab + 1 else tab - 1)
                    } else if (tab == 1 && abs(vy) > 150f && menu == 0) {
                        flingV = -vy / scale()
                        lastFlingNs = System.nanoTime()
                        postInvalidateOnAnimation()
                    }
                }
                tracker?.recycle(); tracker = null
            }
            MotionEvent.ACTION_CANCEL -> { tracker?.recycle(); tracker = null }
        }
        return true
    }

    override fun onDetachedFromWindow() {
        handler.removeCallbacks(handshake)
        io.shutdown()
        super.onDetachedFromWindow()
    }
}
