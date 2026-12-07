package com.aras.client

/** JNI anchor for libhev-socks5-tunnel.so, which registers its natives on this exact class name. */
class TProxyService {
    companion object {
        @JvmStatic external fun TProxyStartService(configPath: String, fd: Int): Boolean
        @JvmStatic external fun TProxyStopService(): Boolean
        @JvmStatic external fun TProxyIsRunning(): Boolean
        @JvmStatic external fun TProxyGetStats(): LongArray?
        init { System.loadLibrary("hev-socks5-tunnel") }
    }
}
