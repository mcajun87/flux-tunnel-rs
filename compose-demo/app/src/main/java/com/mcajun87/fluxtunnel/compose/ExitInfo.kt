package com.mcajun87.fluxtunnel.compose

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** 一次出口探测的结果 */
data class ExitInfo(
  val ip: String,
  val country: String,
  val region: String,
  val city: String,
  val isp: String,
  val ms: Long,
  /** Cloudflare meta 里的边缘节点三字码（如 LHR），其它接口为空 */
  val colo: String = ""
)

/** 从测试网址里取主机名，页面上展示用 */
fun exitHost(url: String): String =
  url.substringAfter("://", url).substringBefore("/").ifBlank { "测试网址" }

/**
 * 走本地 mixed 端口（内核的 http 代理）请求“连接信息测试网址”。
 * 走代理而不是直连，才能看到“用户实际出网的那个 IP”。
 * 兼容两种返回：Cloudflare speed meta（clientIp/asOrganization/colo）和老 ip.sb（ip/isp）。
 */
private fun probe(port: Int, url: String): Result<ExitInfo> = runCatching {
  val proxy = java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", port))
  val conn = java.net.URL(url).openConnection(proxy) as javax.net.ssl.HttpsURLConnection
  conn.connectTimeout = 10000
  conn.readTimeout = 12000
  conn.setRequestProperty(
    "User-Agent",
    "Mozilla/5.0 (Linux; Android 17) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"
  )
  conn.setRequestProperty("Accept", "application/json")
  // speed.cloudflare.com/meta 不带 Referer 会回 403；取网址自己的 origin 当 Referer
  val schemeEnd = url.indexOf("://")
  if (schemeEnd > 0) {
    val slash = url.indexOf('/', schemeEnd + 3)
    conn.setRequestProperty("Referer", if (slash > 0) url.substring(0, slash + 1) else "$url/")
  }
  val t0 = System.currentTimeMillis()
  val body = conn.inputStream.bufferedReader().use { it.readText() }
  val ms = System.currentTimeMillis() - t0
  runCatching { conn.disconnect() }
  val o = org.json.JSONObject(body)
  val colo = o.optJSONObject("colo")?.optString("iata", "") ?: o.optString("colo", "")
  ExitInfo(
    ip = o.optString("ip", "").ifBlank { o.optString("clientIp", "?") },
    country = o.optString("country", "?"),
    region = o.optString("region", ""),
    city = o.optString("city", ""),
    isp = o.optString("isp", "")
      .ifBlank { o.optString("organization", "") }
      .ifBlank { o.optString("asOrganization", "") },
    ms = ms,
    colo = colo
  )
}

@Composable
fun ExitScreen(onBack: () -> Unit) {
  val cs = MaterialTheme.colorScheme
  var loading by remember { mutableStateOf(false) }
  var info by remember { mutableStateOf<ExitInfo?>(null) }
  var err by remember { mutableStateOf<String?>(null) }
  var tick by remember { mutableStateOf(0) }
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val repo = remember { SettingsRepo(ctx) }
  val port = remember { repo.localPort.toIntOrNull() ?: 10808 }
  val url = repo.exitUrl.ifBlank { SettingsRepo.DEFAULT_EXIT_URL }
  val host = exitHost(url)
  val running = Engine.running

  LaunchedEffect(tick, running, url) {
    if (!running) return@LaunchedEffect
    loading = true
    err = null
    val r = withContext(Dispatchers.IO) { probe(port, url) }
    r.onSuccess { info = it }.onFailure { err = it.message ?: "请求失败" }
    loading = false
  }

  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp).verticalScroll(rememberScrollState())) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 8.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("出口检测", style = MaterialTheme.typography.headlineSmall)
        Text(
          if (running) "经 127.0.0.1:$port 走隧道请求 $host" else "启动内核后才能检测",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
      TextButton(onClick = { tick++ }, enabled = running && !loading) {
        if (loading) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        else Text("刷新", color = cs.primary)
      }
    }
    Spacer(Modifier.height(8.dp))

    if (!running) {
      Card(
        shape = CardShape,
        colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer),
        modifier = Modifier.fillMaxWidth()
      ) {
        Column(Modifier.padding(20.dp)) {
          Text("内核未运行", style = MaterialTheme.typography.titleMedium)
          Spacer(Modifier.height(6.dp))
          Text(
            "先回仪表盘点启动。检测走的是内核的本地代理口，不是直连，这样看到的才是真实出口。",
            style = MaterialTheme.typography.bodySmall,
            color = cs.onSurfaceVariant
          )
        }
      }
      return@Column
    }

    Card(
      shape = CardShape,
      colors = CardDefaults.cardColors(containerColor = cs.primaryContainer),
      modifier = Modifier.fillMaxWidth()
    ) {
      Column(Modifier.padding(20.dp)) {
        Text("出口 IP", style = MaterialTheme.typography.labelMedium, color = cs.onPrimaryContainer)
        Spacer(Modifier.height(4.dp))
        Text(
          info?.ip ?: if (loading) "检测中…" else "—",
          style = MaterialTheme.typography.headlineMedium,
          color = cs.onPrimaryContainer
        )
        Spacer(Modifier.height(6.dp))
        Text(
          listOfNotNull(
            info?.country?.takeIf { it.isNotBlank() },
            info?.region?.takeIf { it.isNotBlank() },
            info?.city?.takeIf { it.isNotBlank() }
          ).joinToString(" · ").ifBlank { if (loading) "正在测量延迟" else "—" },
          style = MaterialTheme.typography.bodyMedium,
          color = cs.onPrimaryContainer
        )
        Spacer(Modifier.height(4.dp))
        Text(
          info?.let {
            listOfNotNull(
              "ISP ${it.isp.ifBlank { "未知" }}",
              it.colo.takeIf { c -> c.isNotBlank() }?.let { c -> "CF 边缘 $c" },
              "往返 ${it.ms} ms"
            ).joinToString(" · ")
          } ?: "",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onPrimaryContainer.copy(alpha = 0.85f)
        )
      }
    }

    if (err != null) {
      Spacer(Modifier.height(12.dp))
      Card(
        shape = CardShape,
        colors = CardDefaults.cardColors(containerColor = cs.errorContainer),
        modifier = Modifier.fillMaxWidth()
      ) {
        Column(Modifier.padding(20.dp)) {
          Text("检测失败", style = MaterialTheme.typography.titleSmall, color = cs.onErrorContainer)
          Spacer(Modifier.height(4.dp))
          Text(err!!, style = MaterialTheme.typography.bodySmall, color = cs.onErrorContainer)
        }
      }
    }

    Spacer(Modifier.height(12.dp))
    Card(
      shape = CardShape,
      colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer),
      modifier = Modifier.fillMaxWidth()
    ) {
      Column(Modifier.padding(20.dp)) {
        Text("怎么读这页", style = MaterialTheme.typography.titleSmall)
        Spacer(Modifier.height(6.dp))
        Text(
          "IP 和你本地宽带的 IP 不同、地区是节点所在国家，说明流量确实走了节点；" +
            "如果这里显示的还是本地 IP，通常是没有应用真正进隧道（例如分应用里一个都没勾）。",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
    }
    Spacer(Modifier.height(24.dp))
  }
}
