package com.aras.live

/** Rust entry points (exported from libaras.so). The shell only reports events; all decisions are made in Rust. */
object Bridge {
    @JvmStatic external fun onVpn(up: Boolean)
    @JvmStatic external fun onQr(text: String)
}
