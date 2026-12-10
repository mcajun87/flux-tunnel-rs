package com.mcajun87.fluxtunnel.compose

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.core.app.NotificationCompat

/**
 * 真接管：建立 tun，fd 交给 libflux_tun（hev-socks5-tunnel），
 * 系统流量 → tun → SOCKS5(127.0.0.1:mihomo) → 节点。
 */
class FluxVpnService : VpnService() {
  companion object {
    private const val TAG = "FluxVpn"
    const val ACTION_START = "flux.vpn.start"
    const val ACTION_STOP = "flux.vpn.stop"
    private const val CHANNEL = "flux_vpn"
    private const val NOTIF_ID = 1001
    /** 假 IP 模式里交给系统的 DNS 地址，hev 在本地应答它 */
    private const val TUN_DNS = "198.18.0.2"

    fun start(ctx: Context, port: Int, mtu: Int, dns: String) {
      val i = Intent(ctx, FluxVpnService::class.java).apply {
        action = ACTION_START
        putExtra("port", port)
        putExtra("mtu", mtu)
        putExtra("dns", dns)
      }
      if (Build.VERSION.SDK_INT >= 26) ctx.startForegroundService(i) else ctx.startService(i)
    }

    fun stop(ctx: Context) {
      runCatching {
        ctx.startService(Intent(ctx, FluxVpnService::class.java).setAction(ACTION_STOP))
      }
    }
  }

  private var fd = -1
  /** 必须留住 PFD：detachFd 后 fd 再也关不掉，tun 会一直挂在系统里抢路由 */
  private var pfd: ParcelFileDescriptor? = null
  private var dns = "1.1.1.1"

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_STOP) {
      shutdown()
      return START_NOT_STICKY
    }
    startAsForeground()
    establish(intent)
    return START_STICKY
  }

  override fun onRevoke() {
    Log.w(TAG, "VPN 权限被系统回收")
    shutdown()
    super.onRevoke()
  }

  override fun onDestroy() {
    shutdown()
    super.onDestroy()
  }

  private fun startAsForeground() {
    val nm = getSystemService(NotificationManager::class.java) ?: return
    if (nm.getNotificationChannel(CHANNEL) == null) {
      nm.createNotificationChannel(
        NotificationChannel(CHANNEL, "代理运行状态", NotificationManager.IMPORTANCE_LOW)
      )
    }
    val open = PendingIntent.getActivity(
      this, 0, Intent(this, MainActivity::class.java),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )
    val notif = NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(android.R.drawable.ic_dialog_info)
      .setContentTitle("FluxTunnel 已接管系统流量")
      .setContentText("SOCKS " + Engine.port + " · 点击返回应用")
      .setOngoing(true)
      .setContentIntent(open)
      .build()
    val ok = runCatching {
      if (Build.VERSION.SDK_INT >= 34)
        startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
      else startForeground(NOTIF_ID, notif)
    }
    if (ok.isFailure) {
      Log.w(TAG, "startForeground 失败：" + ok.exceptionOrNull())
      runCatching { startForeground(NOTIF_ID, notif) }
    }
  }

  private fun establish(intent: Intent?) {
    if (fd >= 0) return
    val port = intent?.getIntExtra("port", 10808) ?: 10808
    val mtu = intent?.getIntExtra("mtu", 1500) ?: 1500
    dns = intent?.getStringExtra("dns")?.takeIf { it.isNotBlank() } ?: "1.1.1.1"

    val builder = Builder()
      .setSession("FluxTunnel")
      .setMtu(mtu)
      .addAddress("172.19.0.1", 30)
      .addRoute("0.0.0.0", 0)
      .addDnsServer(TUN_DNS)
      .setBlocking(false)

    // 分应用代理（照 v2rayNG）：本应用自己（含 mihomo 内核进程）必须排除在 tun 之外，
    // 否则内核连节点服务器的流量会被自己抓回来，形成回环。
    val sp = getSharedPreferences("flux.settings", MODE_PRIVATE)
    val appEnabled = sp.getBoolean("appEnabled", false)
    val appBypass = sp.getBoolean("appBypass", false)
    val picked = sp.getStringSet("appList", emptySet())?.toSet().orEmpty()
    when {
      // 勾选的走代理，未勾选直连；没勾任何应用 = 全部直连
      appEnabled && !appBypass && picked.isNotEmpty() -> picked.forEach { pkg ->
        runCatching { builder.addAllowedApplication(pkg) }
          .onFailure { Log.w(TAG, "允许 $pkg 失败：$it") }
      }
      // 勾选的直连，其余走代理
      appEnabled && appBypass && picked.isNotEmpty() -> {
        runCatching { builder.addDisallowedApplication(packageName) }
        picked.forEach { pkg ->
          runCatching { builder.addDisallowedApplication(pkg) }
            .onFailure { Log.w(TAG, "绕过 $pkg 失败：$it") }
        }
      }
      else -> runCatching { builder.addDisallowedApplication(packageName) }
        .onFailure { Log.w(TAG, "排除自身失败：$it") }
    }
    Log.i(TAG, "appEnabled=$appEnabled bypass=$appBypass picked=${picked.size}")

    val desc: ParcelFileDescriptor? = runCatching { builder.establish() }
      .onFailure { Log.e(TAG, "establish 失败：$it") }
      .getOrNull()
    if (desc == null) {
      Tunnel.error = "VPN 建立失败（可能未授权）"
      stopSelf()
      return
    }
    pfd = desc
    fd = desc.fd

    val cfg = buildString {
      append("tunnel:\n  mtu: ").append(mtu).append("\n  ipv4: 172.19.0.1\n")
      append("socks5:\n  port: ").append(port).append("\n  address: 127.0.0.1\n  udp: 'udp'\n")
      // 假 IP 模式：DNS 由 hev 本地应答（合成 198.18.x.x），
      // 真正连出去时按域名交给 mihomo，避免 UDP DNS 走不通导致全盘解析失败
      append("mapdns:\n  address: ").append(TUN_DNS).append("\n  port: 53\n")
      append("  network: 198.18.0.0\n  netmask: 255.254.0.0\n  cache-size: 8192\n")
      append("misc:\n  task-stack-size: 86016\n  connect-timeout: 10000\n  log-level: info\n")
    }
    Log.i(TAG, "tun fd=$fd dns=$dns port=$port mtu=$mtu")
    if (!Tunnel.start(cfg, fd)) {
      Tunnel.error = "隧道线程启动失败"
      shutdown()
      return
    }
    Tunnel.resetStats()
    Tunnel.error = null
  }

  private fun shutdown() {
    Tunnel.stop()
    // 先停隧道线程，再关 PFD：关掉它系统才会拆除 tun 接口和它带的全量路由，
    // 否则接口会一直留着（表现为“断开后依然没网 / 再连一次流量走死接口”）。
    runCatching { pfd?.close() }.onFailure { Log.w(TAG, "关闭 tun fd 失败：$it") }
    pfd = null
    fd = -1
    runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
    stopSelf()
  }
}
