package com.mcajun87.fluxtunnel.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

data class Conn(
  val id: String,
  val host: String,
  val dest: String,
  val network: String,
  val rule: String,
  val chain: String,
  val up: Long,
  val down: Long,
  val started: String
)

data class ConnSnapshot(val conns: List<Conn>, val down: Long, val up: Long)

object ConnStore {
  /** 从 mihomo /connections 读实时连接与累计流量；内核没跑返回 null */
  fun snap(max: Int = 200): ConnSnapshot? {
    val o = Controller.getJson("/connections") ?: return null
    val arr = o.optJSONArray("connections") ?: return ConnSnapshot(emptyList(), 0, 0)
    val down = o.optLong("downloadTotal", 0)
    val up = o.optLong("uploadTotal", 0)
    val out = ArrayList<Conn>(arr.length())
    for (i in 0 until arr.length()) {
      val c = arr.optJSONObject(i) ?: continue
      val meta = c.optJSONObject("metadata")
      val host = meta?.optString("host", "")?.takeIf { it.isNotEmpty() }
        ?: meta?.optString("destinationIP", "?") ?: "?"
      val dest = meta?.optString("destinationIP", "") ?: ""
      val dport = meta?.optString("destinationPort", "") ?: ""
      val rule = runCatching {
        val r = c.optString("rule", "")
        val p = c.optString("rulePayload", "")
        if (p.isEmpty()) r else "$r · $p"
      }.getOrDefault("")
      val chain = runCatching {
        val a = c.optJSONArray("chains")
        if (a == null) "" else (0 until a.length()).joinToString(" › ") { a.optString(it) }
      }.getOrDefault("")
      out.add(
        Conn(
          id = c.optString("id"),
          host = host,
          dest = if (dport.isNotEmpty()) "$dest:$dport" else dest,
          network = meta?.optString("network", "") ?: "",
          rule = rule,
          chain = chain,
          up = c.optLong("upload", 0),
          down = c.optLong("download", 0),
          started = c.optString("start", "")
        )
      )
      if (out.size >= max) break
    }
    return ConnSnapshot(out.sortedByDescending { it.up + it.down }, down, up)
  }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConnectionsScreen(onBack: () -> Unit) {
  val cs = MaterialTheme.colorScheme
  var conns by remember { mutableStateOf<List<Conn>>(emptyList()) }
  var live by remember { mutableStateOf(false) }
  var down by remember { mutableStateOf(0L) }
  var up by remember { mutableStateOf(0L) }
  var tick by remember { mutableStateOf(0L) }
  LaunchedEffect(Unit) {
    while (true) {
      val r = withContext(Dispatchers.IO) { runCatching { ConnStore.snap() }.getOrNull() }
      withContext(Dispatchers.Main) {
        if (r != null) {
          conns = r.conns
          down = r.down
          up = r.up
          live = true
        } else {
          live = false
          conns = emptyList()
          down = 0
          up = 0
        }
        tick = System.currentTimeMillis()
      }
      delay(2000)
    }
  }
  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("连接", style = MaterialTheme.typography.headlineSmall)
        Text(
          if (live) "${conns.size} 条活动 · 累计 ↓${fmtBytes(down)} ↑${fmtBytes(up)}"
          else "内核未运行 · 启动后这里显示实时连接",
          style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant,
          maxLines = 1, overflow = TextOverflow.Ellipsis
        )
      }
      Text(
        if (live) "实时" else "离线",
        style = MaterialTheme.typography.labelSmall,
        color = if (live) cs.primary else cs.onSurfaceVariant
      )
    }
    Spacer(Modifier.height(12.dp))
    if (conns.isEmpty()) {
      Card(shape = RoundedCornerShape(20.dp), colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer)) {
        Column(Modifier.padding(18.dp)) {
          Text(
            if (live) "当前没有活动连接，打开浏览器或任意 App 触发流量再看" else "启动内核后自动采集",
            style = MaterialTheme.typography.bodyMedium, color = cs.onSurfaceVariant
          )
        }
      }
      return@Column
    }
    LazyColumn(
      verticalArrangement = Arrangement.spacedBy(8.dp),
      contentPadding = PaddingValues(bottom = 24.dp)
    ) {
      items(conns, key = { it.id + it.host }) { c ->
        Card(shape = RoundedCornerShape(18.dp), colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer)) {
          Column(Modifier.padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
              Box(
                Modifier.size(36.dp).clip(RoundedCornerShape(12.dp)).background(cs.secondary.copy(alpha = 0.12f)),
                contentAlignment = Alignment.Center
              ) { Text(c.network.take(2).uppercase().ifEmpty { "TCP" }, color = cs.secondary, style = MaterialTheme.typography.labelSmall) }
              Spacer(Modifier.width(10.dp))
              Column(Modifier.weight(1f)) {
                Text(c.host, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(c.dest, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
              }
              Text("↑${fmtBytes(c.up)} ↓${fmtBytes(c.down)}", style = MaterialTheme.typography.labelSmall, color = cs.onSurfaceVariant)
            }
            if (c.chain.isNotEmpty() || c.rule.isNotEmpty()) {
              Spacer(Modifier.height(6.dp))
              Text(
                listOf(c.rule, c.chain).filter { it.isNotEmpty() }.joinToString("  ·  "),
                style = MaterialTheme.typography.labelSmall, color = cs.tertiary, maxLines = 1, overflow = TextOverflow.Ellipsis
              )
            }
          }
        }
      }
    }
  }
}
