package com.mcajun87.fluxtunnel.compose

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.net.InetSocketAddress
import java.net.Socket

/**
 * 内核进程管理：把随包的 mihomo（jniLibs 里的 libmihomo.so）拉起来，
 * 配置由 Rust 侧生成（JSON 同时也是合法 YAML）。
 */
object Engine {
  var running by mutableStateOf(false)
    private set
  /** 内核启动时刻（uptime 用），0 = 未启动 */
  var startedAt by mutableStateOf(0L)
    private set
  var busy by mutableStateOf(false)
    private set
  var message by mutableStateOf("未运行")
    private set
  var port by mutableStateOf(10808)
  var lastLog by mutableStateOf("")
    private set
  var coreFound by mutableStateOf(false)
    private set
  /** 订阅下标 → 内核配置里的节点名（全量配置下才完整） */
  var clashNames by mutableStateOf<Map<Int, String>>(emptyMap())
    private set

  fun clashName(idx: Int): String? = clashNames[idx]

  private var process: Process? = null

  fun coreFile(ctx: Context): File = File(ctx.applicationInfo.nativeLibraryDir, "libmihomo.so")

  fun refresh(ctx: Context) {
    coreFound = coreFile(ctx).exists()
  }

  private fun canConnect(p: Int, timeoutMs: Int = 400): Boolean = runCatching {
    Socket().use { s ->
      s.connect(InetSocketAddress("127.0.0.1", p), timeoutMs)
      true
    }
  }.getOrDefault(false)

  /** SOCKS5 握手探活：证明端口确实是代理内核在听。 */
  fun socksProbe(p: Int, host: String = "1.1.1.1", targetPort: Int = 80, timeoutMs: Int = 1500): Boolean =
    runCatching {
      Socket().use { s ->
        s.soTimeout = timeoutMs
        s.connect(InetSocketAddress("127.0.0.1", p), timeoutMs)
        s.getOutputStream().write(byteArrayOf(5, 1, 0))
        s.getOutputStream().flush()
        val greeting = ByteArray(2)
        s.getInputStream().read(greeting)
        if (greeting[0].toInt() != 5 || greeting[1].toInt() != 0) return@use false
        val req = byteArrayOf(5, 1, 0, 1, 0, 0, 0, 0, 0, 0)
        // 目标地址用 IP 直连，规避内核侧 DNS 差异
        val parts = host.split(".")
        if (parts.size == 4) {
          for (i in 0..3) req[4 + i] = parts[i].toInt().toByte()
        }
        req[8] = (targetPort shr 8).toByte()
        req[9] = targetPort.toByte()
        s.getOutputStream().write(req)
        s.getOutputStream().flush()
        val reply = ByteArray(10)
        s.getInputStream().read(reply)
        reply[1].toInt() == 0
      }
    }.getOrDefault(false)

  /** 阻塞调用，请放在 IO 线程里。 */
  fun start(ctx: Context, node: NodeItem, done: (Boolean, String) -> Unit) {
    if (busy || running) return
    busy = true
    message = "启动内核…"
    try {
      val core = coreFile(ctx)
      if (!core.exists()) {
        message = "未找到内核 libmihomo.so"
        done(false, message)
        return
      }
      val body = NodeStore.rawText(ctx)
      // 设置页里的 DNS 真正进内核 dns.nameserver（只用 IP 型解析器：
      // DoH 在代理未就绪时会解析失败，mihomo 会直接 fatal）
      val sp = ctx.getSharedPreferences("flux.settings", Context.MODE_PRIVATE)
      val dns = listOf("directDns" to "223.5.5.5", "vpnDns" to "1.1.1.1")
        .map { (k, def) -> sp.getString(k, def).orEmpty().trim() }
        .filter { it.isNotEmpty() && !it.startsWith("http") }
        .distinct()
        .joinToString(",")
      val cfg = NativeBridge.engineAll(body, port, node.idx, dns)
      if (cfg == null) {
        message = "无法生成内核配置（Rust 侧返回空）"
        done(false, message)
        return
      }
      clashNames = cfg.names
      val dir = File(ctx.filesDir, "engine").apply { mkdirs() }
      File(dir, "config.yaml").writeText(cfg.yaml)
      val p = ProcessBuilder(core.absolutePath, "-d", dir.absolutePath, "-f", File(dir, "config.yaml").absolutePath)
        .redirectErrorStream(true)
        .start()
      process = p
      Thread {
        runCatching {
          p.inputStream.bufferedReader().forEachLine { line ->
            lastLog = line
            android.util.Log.i("FluxEngine", line)
          }
        }
      }.apply { isDaemon = true }.start()

      var waited = 0
      while (waited < 10000 && !canConnect(port)) {
        if (!p.isAlive) break
        Thread.sleep(300)
        waited += 300
      }
      if (!p.isAlive) {
        running = false
        message = "内核退出：" + lastLog.take(120)
        done(false, message)
        return
      }
      running = canConnect(port)
      if (running) startedAt = System.currentTimeMillis()
      message = if (running) "内核已就绪 · SOCKS $port · ${clashNames.size} 节点" else "内核未监听 $port"
      done(running, message)
    } catch (t: Throwable) {
      message = "启动失败：" + (t.message ?: t.javaClass.simpleName)
      running = false
      done(false, message)
    } finally {
      busy = false
    }
  }

  /** 运行中切节点：走内核 REST，不重启，隧道也不断 */
  fun select(node: NodeItem): Boolean {
    if (!running) return false
    val name = clashName(node.idx) ?: return false
    return Controller.select(name)
  }

  fun stop() {
    runCatching { process?.destroy() }
    process = null
    running = false
    startedAt = 0L
    clashNames = emptyMap()
    message = "未运行"
  }
}
