package com.mcajun87.fluxtunnel.compose

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import android.util.Log

/**
 * tun2socks 桥（libflux_tun.so + libhev-socks5-tunnel.so）：
 * VpnService 拿到 tun fd 后交给 hev，由它把系统流量转成 SOCKS5 交给 mihomo。
 */
object Tunnel {
  /** 隧道库是否随包可用 */
  var available by mutableStateOf(false)
    private set
  /** 隧道线程是否在跑（系统流量确实被接管） */
  var active by mutableStateOf(false)
    private set
  var error by mutableStateOf<String?>(null)
  var upBytes by mutableStateOf(0L)
    private set
  var downBytes by mutableStateOf(0L)
    private set
  var upRate by mutableStateOf(0L)
    private set
  var downRate by mutableStateOf(0L)
    private set

  private var lastUp = 0L
  private var lastDown = 0L
  private var lastAt = 0L

  init {
    available = runCatching { System.loadLibrary("flux_tun"); true }.getOrDefault(false)
    if (!available) Log.w("FluxTun", "libflux_tun 未加载")
  }

  private external fun nativeStart(cfg: String, fd: Int): Boolean
  private external fun nativeStop(): Boolean
  private external fun nativeRunning(): Boolean
  private external fun nativeStats(): LongArray

  fun start(cfg: String, fd: Int): Boolean {
    if (!available) {
      error = "隧道库缺失"
      return false
    }
    val ok = runCatching { nativeStart(cfg, fd) }.getOrDefault(false)
    active = ok
    if (!ok) error = "hev 启动失败"
    lastAt = 0L
    return ok
  }

  fun stop() {
    runCatching { nativeStop() }
    active = false
    lastUp = 0
    lastDown = 0
    lastAt = 0
  }

  /** 每秒调一次：刷新累计字节和瞬时速率 */
  fun tick() {
    if (!available) return
    val s = runCatching { nativeStats() }.getOrNull() ?: return
    active = runCatching { nativeRunning() }.getOrDefault(false)
    val up = s[1]
    val down = s[3]
    val now = System.currentTimeMillis()
    if (lastAt != 0L && now > lastAt) {
      val dt = (now - lastAt) / 1000.0
      upRate = ((up - lastUp) / dt).toLong().coerceAtLeast(0)
      downRate = ((down - lastDown) / dt).toLong().coerceAtLeast(0)
    }
    lastUp = up
    lastDown = down
    lastAt = now
    upBytes = up
    downBytes = down
  }

  fun resetStats() {
    upBytes = 0
    downBytes = 0
    upRate = 0
    downRate = 0
    lastUp = 0
    lastDown = 0
    lastAt = 0
  }
}
