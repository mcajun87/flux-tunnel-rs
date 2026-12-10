package com.mcajun87.fluxtunnel.compose

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import java.util.Collections
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

data class NodeItem(
  val name: String,
  val protocol: String,
  val server: String,
  val port: Int = 0,
  val idx: Int = -1
)

/** 全局选中的节点（单例，够用到接内核为止） */
object AppState {
  var selected by mutableStateOf<NodeItem?>(null)
}

object NodeStore {
  private var cache: List<NodeItem>? = null

  /** 当前订阅原文：自定义文件优先，否则随包内置 */
  fun rawText(ctx: Context): String {
    val f = java.io.File(ctx.filesDir, "sub.txt")
    if (f.exists() && f.length() > 512) return f.readText()
    return ctx.assets.open("sub-mini.txt").bufferedReader().use { it.readText() }
  }

  fun hasCustom(ctx: Context): Boolean {
    val f = java.io.File(ctx.filesDir, "sub.txt")
    return f.exists() && f.length() > 512
  }

  /** 拉远程订阅：先解析校验，成功才落盘，避免把坏数据写进去 */
  fun download(ctx: Context, url: String): Pair<Boolean, String> {
    val u = url.trim()
    if (!u.startsWith("http://") && !u.startsWith("https://")) {
      return false to "订阅链接要 http:// 或 https:// 开头"
    }
    return try {
      val conn = (java.net.URL(u).openConnection() as java.net.HttpURLConnection).apply {
        connectTimeout = 15000
        readTimeout = 25000
        instanceFollowRedirects = true
        setRequestProperty("User-Agent", "clash-verge/v2 FluxTunnel")
        setRequestProperty("Accept", "*/*")
      }
      val text = conn.inputStream.bufferedReader().use { it.readText() }
      runCatching { conn.disconnect() }
      if (text.length < 200) return false to "响应过短（${text.length} 字节）"
      val count = NativeBridge.nodes(text)?.size ?: 0
      if (count == 0) return false to "下载到了内容但解析不出节点"
      java.io.File(ctx.filesDir, "sub.txt").writeText(text)
      cache = null
      true to "已更新 $count 个节点"
    } catch (e: Exception) {
      false to (e.message ?: "网络错误")
    }
  }

  /** 优先走 Rust（内含 base64/订阅格式的完整解析），失败才退回 Kotlin 简易解析。 */
  fun load(ctx: Context): List<NodeItem> {
    cache?.let { return it }
    val raw = rawText(ctx)
    val list = NativeBridge.nodes(raw) ?: fallback(raw)
    cache = list
    return list
  }

  /** 丢掉缓存重新解析（“更新订阅”用），同时把已选节点换成新列表里的同一个，避免指向旧对象 */
  fun reload(ctx: Context): List<NodeItem> {
    cache = null
    val fresh = load(ctx)
    AppState.selected?.let { old ->
      AppState.selected = fresh.firstOrNull { it.idx == old.idx }
    }
    return fresh
  }

  private fun fallback(raw: String): List<NodeItem> {
    var text = raw
    if (!text.contains("://")) {
      text = runCatching {
        String(android.util.Base64.decode(text.trim(), android.util.Base64.DEFAULT), Charsets.UTF_8)
      }.getOrDefault(text)
    }
    return text.lineSequence().mapNotNull { parse(it) }.toList()
  }

  private fun parse(line: String): NodeItem? {
    val t = line.trim()
    if (t.isEmpty() || t.startsWith("#")) return null
    val scheme = t.substringBefore("://", "")
    if (scheme.isEmpty()) return null
    val body = t.substringAfter("://", "")
    val name = runCatching { Uri.decode(body.substringAfter("#", "")) }.getOrNull().orEmpty()
    val server = body.substringBefore("#", "").substringAfter("@", "").substringBefore("?").substringBefore(":").ifEmpty { "—" }
    return NodeItem(
      name = name.ifEmpty { "$scheme 节点" },
      protocol = scheme.uppercase(),
      server = server
    )
  }

  fun key(n: NodeItem): String = n.server + ":" + n.port
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NodesScreen(onBack: () -> Unit) {
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val nodes = remember { NodeStore.load(ctx) }
  var query by remember { mutableStateOf("") }
  var latency by remember { mutableStateOf<Map<String, Int>>(emptyMap()) }
  var testing by remember { mutableStateOf(false) }
  var sortByLatency by remember { mutableStateOf(false) }
  var onlyAlive by remember { mutableStateOf(false) }
  val scope = rememberCoroutineScope()
  val cs = MaterialTheme.colorScheme

  val aliveCount = remember(nodes, latency) {
    nodes.count { (latency[NodeStore.key(it)] ?: 0) > 0 }
  }
  val shown = remember(query, nodes, latency, sortByLatency, onlyAlive) {
    var filtered = if (query.isBlank()) nodes else nodes.filter {
      it.name.contains(query, true) || it.server.contains(query, true)
    }
    // “只看可用”按本次测速结果过滤：延迟 <= 0 就是超时/连不通
    if (onlyAlive && latency.isNotEmpty()) {
      filtered = filtered.filter { (latency[NodeStore.key(it)] ?: 0) > 0 }
    }
    if (sortByLatency) filtered.sortedBy { latency[NodeStore.key(it)] ?: Int.MAX_VALUE } else filtered
  }

  val realMode = Engine.running

  fun runTest() {
    if (testing) return
    testing = true
    scope.launch {
      // 内核在跑：走 /proxies/{name}/delay，测的是“这个节点能不能真的出网”；
      // 内核没跑：只能做服务器 TCP 握手，测的是“服务器端口通不通”。
      val sem = Semaphore(12)
      val results = Collections.synchronizedMap(HashMap<String, Int>())
      withContext(Dispatchers.IO) {
        nodes.mapNotNull { n ->
          val clashName = if (realMode) Engine.clashName(n.idx) else null
          if (realMode && clashName == null) null
          else async {
            sem.withPermit {
              val ms = if (realMode)
                Controller.delay(clashName!!, timeoutMs = 3000).toInt()
              else
                NativeBridge.ping(n.server, n.port, 2500)
              results[NodeStore.key(n)] = ms
            }
          }
        }.awaitAll()
      }
      latency = HashMap(results)
      testing = false
      // 测完顺手把最快的可用节点选上：免得上来的默认节点是死的，连上却不出网
      if (AppState.selected == null) {
        val best = nodes.minByOrNull { latency[NodeStore.key(it)]?.takeIf { ms -> ms > 0 } ?: Int.MAX_VALUE }
        if (best != null && (latency[NodeStore.key(best)] ?: 0) > 0) {
          AppState.selected = best
          if (Engine.running) withContext(Dispatchers.IO) { Engine.select(best) }
        }
      }
    }
  }

  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("节点", style = MaterialTheme.typography.headlineSmall)
        Text(
          "${nodes.size} 个 · " + (if (NodeStore.hasCustom(ctx)) "自定义订阅" else "内置订阅") + " · " +
            if (NativeBridge.loaded) "Rust ${NativeBridge.coreVersion()}" else "Kotlin 兜底",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
      TextButton(onClick = { runTest() }, enabled = !testing) {
        if (testing) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        else Text("测速", color = cs.primary, style = MaterialTheme.typography.titleSmall)
      }
    }
    Spacer(Modifier.height(4.dp))
    OutlinedTextField(
      value = query, onValueChange = { query = it },
      placeholder = { Text("搜索节点名或地址") },
      singleLine = true,
      shape = RoundedCornerShape(20.dp),
      keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
      modifier = Modifier.fillMaxWidth()
    )
    Spacer(Modifier.height(8.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
      FilterChip(
        selected = sortByLatency,
        onClick = { sortByLatency = !sortByLatency },
        label = { Text("按延迟排序") }
      )
      Spacer(Modifier.width(8.dp))
      FilterChip(
        selected = onlyAlive,
        enabled = latency.isNotEmpty(),
        onClick = { onlyAlive = !onlyAlive },
        label = { Text(if (latency.isEmpty()) "只看可用" else "只看可用 $aliveCount") }
      )
      Spacer(Modifier.weight(1f))
      Text(
        if (latency.isEmpty()) "未测速" else "已测 ${latency.size} 个 · " + if (realMode) "走代理实测" else "仅服务器握手",
        style = MaterialTheme.typography.labelSmall,
        color = cs.onSurfaceVariant
      )
    }
    Spacer(Modifier.height(8.dp))
    LazyColumn(
      verticalArrangement = Arrangement.spacedBy(8.dp),
      contentPadding = androidx.compose.foundation.layout.PaddingValues(bottom = 24.dp),
      modifier = Modifier.fillMaxSize()
    ) {
      items(shown, key = { NodeStore.key(it) + it.name }) { n ->
        val ms = latency[NodeStore.key(n)]
        val sel = AppState.selected == n
        Card(
          shape = RoundedCornerShape(20.dp),
          colors = CardDefaults.cardColors(
            containerColor = if (sel) cs.secondaryContainer.copy(alpha = 0.55f) else cs.surfaceContainer
          ),
          modifier = Modifier.fillMaxWidth().clickable {
            AppState.selected = n
            if (Engine.running) scope.launch(Dispatchers.IO) { Engine.select(n) }
            onBack()
          }
        ) {
          Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
              Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(
                if (sel) cs.secondary.copy(alpha = 0.26f) else cs.secondary.copy(alpha = 0.12f)
              ),
              contentAlignment = Alignment.Center
            ) { Text(shortProto(n.protocol), color = cs.secondary, style = MaterialTheme.typography.labelMedium) }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
              Text(n.name, style = MaterialTheme.typography.titleSmall, maxLines = 1)
              Text(
                if (n.port > 0) "${n.server}:${n.port}" else n.server,
                style = MaterialTheme.typography.bodySmall,
                color = cs.onSurfaceVariant,
                maxLines = 1
              )
            }
            when {
              ms == null -> Text("—", color = cs.onSurfaceVariant, style = MaterialTheme.typography.labelMedium)
              ms < 0 -> Text("超时", color = cs.error, style = MaterialTheme.typography.labelMedium)
              else -> Text(
                "$ms ms",
                color = when {
                  ms < 200 -> cs.primary
                  ms < 600 -> cs.secondary
                  else -> cs.error
                },
                style = MaterialTheme.typography.labelMedium
              )
            }
          }
        }
      }
    }
  }
}
fun shortProto(p: String): String = when (p.uppercase()) {
  "VLESS" -> "VL"
  "VMESS" -> "VM"
  "TROJAN" -> "TR"
  "HYSTERIA2", "HY2" -> "HY"
  "TUIC" -> "TU"
  "ANYTLS" -> "AT"
  else -> p.take(2)
}

