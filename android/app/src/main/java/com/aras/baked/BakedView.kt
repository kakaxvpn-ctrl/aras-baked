package com.aras.baked

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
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
 *  - rest            -> one baked frame
 *  - scroll (Servers) -> frame index = scroll offset ("scrubbing")
 *  - transitions     -> baked sequences (connect, menu morphs), played by time
 *  - tab swipe       -> slide between two baked frames
 *  - timer / speeds  -> drawn live over the frames (the "label layer")
 *  - a hidden hit layer (rects from manifest.json) turns touches into actions
 *
 * Everything is plain android.* APIs: no AndroidX, no Compose.
 */
class BakedView(context: Context) : View(context) {

    // ---------------------------------------------------------------- manifest
    private class Seq(val n: Int, val fps: Float)
    private class Live(val x: Float, val y: Float, val w: Float, val size: Float, val center: Boolean, val color: Int)

    private val seqs = HashMap<String, Seq>()
    private val hits = HashMap<String, FloatArray>()
    private var designW = 402f
    private var designH = 874f
    private var stepPt = 3f
    private var maxScrollPt = 308f
    private lateinit var liveTimer: Live
    private lateinit var liveDown: Live
    private lateinit var liveUp: Live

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

    private val tabNames = arrayOf("connect", "servers", "tools", "settings")
    private val handler = Handler(Looper.getMainLooper())
    private val handshake = Runnable { onHandshake() }

    // ---------------------------------------------------------------- frames
    private val cache = object : LruCache<String, Bitmap>(CACHE_BYTES) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }
    private val io = Executors.newSingleThreadExecutor()
    private val pending = HashSet<String>()
    private var lastBitmap: Bitmap? = null
    private var misses = 0

    // ---------------------------------------------------------------- paints
    private val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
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
        val l = m.getJSONObject("live")
        liveTimer = parseLive(l.getJSONObject("timer"))
        liveDown = parseLive(l.getJSONObject("download"))
        liveUp = parseLive(l.getJSONObject("upload"))
        textPaint.typeface = Typeface.createFromAsset(context.assets, "fonts/Inter-SemiBold.ttf")
        for (name in listOf("off", "tools", "settings", "connect_start", "connecting")) preload(name)
        request("servers", 0)
    }

    private fun parseLive(o: JSONObject) = Live(
        o.getDouble("x").toFloat(), o.getDouble("y").toFloat(), o.getDouble("w").toFloat(),
        o.getDouble("size").toFloat(), o.getString("align") == "center", Color.parseColor(o.getString("color")),
    )

    // ================================================================ frame loading
    private fun key(seq: String, i: Int) = "$seq/${i.toString().padStart(4, '0')}"

    private fun request(seq: String, i: Int) {
        val k = key(seq, i)
        if (cache.get(k) != null) return
        synchronized(pending) { if (!pending.add(k)) return }
        io.execute {
            try {
                val opts = BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.RGB_565 }
                val bmp = context.assets.open("frames/$k.jpg").use { BitmapFactory.decodeStream(it, null, opts) }
                if (bmp != null) cache.put(k, bmp)
            } catch (e: Exception) {
            } finally {
                synchronized(pending) { pending.remove(k) }
                postInvalidateOnAnimation()
            }
        }
    }

    private fun preload(seq: String) {
        val n = seqs[seq]?.n ?: return
        for (i in 0 until n) request(seq, i)
    }

    private fun bitmap(seq: String, i: Int): Bitmap? {
        val b = cache.get(key(seq, i))
        if (b == null) {
            misses++
            request(seq, i)
        }
        return b
    }

    // ================================================================ geometry
    private fun scale() = min(width / designW, height / designH)
    private fun ox() = (width - designW * scale()) / 2f
    private fun oy() = (height - designH * scale()) / 2f

    // ================================================================ actions
    private fun startPlay(seq: String, loop: Boolean = false, onDone: (() -> Unit)? = null) {
        preload(seq)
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

    private fun menuAllowed(): Boolean {
        if (play != null || tabAnim != null || menu != 0) return false
        return when (tab) {
            0 -> conn == Conn.OFF
            1 -> scrollPt <= 1.5f
            else -> true
        }
    }

    private fun openMenu() {
        if (!menuAllowed()) return
        menu = 1
        startPlay("menu_open_${tabNames[tab]}") { menu = 2 }
    }

    private fun closeMenu() {
        if (menu != 2) return
        menu = 3
        startPlay("menu_close_${tabNames[tab]}") { menu = 0 }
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

    private fun handleTap(px: Float, py: Float) {
        val s = scale()
        val x = (px - ox()) / s
        val y = (py - oy()) / s
        if (menu == 2) { closeMenu(); return }
        if (menu != 0 || tabAnim != null) return
        when {
            contains(hits["more"], x, y) -> openMenu()
            contains(hits["tabbar"], x, y) -> {
                val r = hits["tabbar"]!!
                switchTab(((x - r[0]) / (r[2] / 4f)).toInt().coerceIn(0, 3)) // LTR: first tab on the left
            }
            tab == 0 && contains(hits["connect"], x, y) -> onConnectTap()
            tab == 0 && contains(hits["server_card"], x, y) -> switchTab(1)
        }
    }

    // ================================================================ which frame
    private fun restFrame(t: Int, scroll: Float): Pair<String, Int> {
        if (menu == 2) return "menu_open_${tabNames[t]}" to (seqs["menu_open_${tabNames[t]}"]!!.n - 1)
        return when (t) {
            0 -> when (conn) {
                Conn.ON -> "on" to 0
                Conn.CONNECTING -> "connecting" to 0
                Conn.TO_ON -> "to_on" to (seqs["to_on"]!!.n - 1)
                else -> "off" to 0
            }
            1 -> "servers" to (scroll / stepPt).roundToInt().coerceIn(0, seqs["servers"]!!.n - 1)
            2 -> "tools" to 0
            else -> "settings" to 0
        }
    }

    private fun currentFrame(now: Long): Pair<String, Int> {
        val p = play
        if (p != null) {
            val sq = seqs[p.seq]!!
            val f = ((now - p.start) / 1e9 * sq.fps).toInt()
            if (p.loop) {
                needFrame = true
                return p.seq to (f % sq.n)
            }
            if (f >= sq.n) {
                play = null
                p.onDone?.invoke()
                return currentFrame(now)
            }
            needFrame = true
            return p.seq to f
        }
        return restFrame(tab, scrollPt)
    }

    // ================================================================ drawing
    private fun drawFrame(c: Canvas, seq: String, i: Int, dxPx: Float) {
        var b = bitmap(seq, i)
        if (b != null) lastBitmap = b else b = lastBitmap
        if (b == null) return
        val s = scale()
        dst.set(ox() + dxPx, oy(), ox() + dxPx + designW * s, oy() + designH * s)
        c.drawBitmap(b, null, dst, bitmapPaint)
        if (seq == "servers") { // keep the neighbours of the scrub position warm
            val n = seqs["servers"]!!.n
            for (d in -8..8) if (i + d in 0 until n) request("servers", i + d)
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
        val anim = tabAnim
        if (anim != null) {
            val p = ((t0 - anim.start) / 1e9f / 0.24f).coerceIn(0f, 1f)
            val e = 1f - (1f - p) * (1f - p) * (1f - p)
            val dir = if (anim.to > anim.from) 1f else -1f
            val w = designW * scale()
            val a = restFrame(anim.from, anim.fromScroll)
            val b = restFrame(anim.to, 0f)
            drawFrame(c, a.first, a.second, -dir * e * w)
            drawFrame(c, b.first, b.second, dir * (1f - e) * w)
            if (p >= 1f) tabAnim = null else needFrame = true
        } else {
            val f = currentFrame(t0)
            drawFrame(c, f.first, f.second, 0f)
            if (tab == 0 && menu == 0 && (conn == Conn.ON || conn == Conn.TO_ON)) drawLive(c, t0)
        }
        drawMs = drawMs * 0.9f + (System.nanoTime() - t0) / 1e6f * 0.1f
        hudPaint.textSize = 11f * resources.displayMetrics.density
        c.drawText(String.format(Locale.US, "draw %.1f ms  miss %d  cache %d MB", drawMs, misses, cache.size() / (1024 * 1024)), 8f, 14f * resources.displayMetrics.density, hudPaint)
        if (needFrame) postInvalidateOnAnimation()
        else if (conn == Conn.ON && tab == 0) postInvalidateDelayed(250)
    }

    private fun drawLive(c: Canvas, now: Long) {
        val t = (now - connectedAt) / 1e9f
        val secs = 754 + t.toInt()
        text(c, liveTimer, String.format(Locale.US, "%02d:%02d:%02d", secs / 3600, secs / 60 % 60, secs % 60))
        text(c, liveDown, String.format(Locale.US, "%.1f MB/s", 12.4f + 3.1f * sin(t * 0.9f)))
        text(c, liveUp, String.format(Locale.US, "%.1f MB/s", 1.8f + 0.6f * cos(t * 1.3f)))
    }

    private fun text(c: Canvas, l: Live, s: String) {
        val sc = scale()
        textPaint.color = l.color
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

    private companion object {
        /** RGB_565 frames are ~1.6 MB each: this holds about 55 of them. */
        const val CACHE_BYTES = 90 * 1024 * 1024
    }
}
