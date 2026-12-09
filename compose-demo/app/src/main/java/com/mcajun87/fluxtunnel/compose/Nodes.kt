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

data class NodeItem(val name: String, val protocol: String, val server: String, val port: Int = 0)

/** 全局选中的节点（单例，够用到接内核为止） */
object AppState {
  var selected by mutableStateOf<NodeItem?>(null)
}

object NodeStore {
  private var cache: List<NodeItem>? = null

  /** 优先走 Rust（内含 base64/订阅格式的完整解析），失败才退回 Kotlin 简易解析。 */
  fun load(ctx: Context): List<NodeItem> {
    cache?.let { return it }
    val raw = ctx.assets.open("sub-mini.txt").bufferedReader().use { it.readText() }
    val list = NativeBridge.nodes(raw) ?: fallback(raw)
    cache = list
    return list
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
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NodesScreen(onBack: () -> Unit) {
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val nodes by remember { mutableStateOf(NodeStore.load(ctx)) }
  var query by remember { mutableStateOf("") }
  val cs = MaterialTheme.colorScheme
  val shown = remember(query, nodes) {
    if (query.isBlank()) nodes else nodes.filter { it.name.contains(query, true) || it.server.contains(query, true) }
  }

  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("节点", style = MaterialTheme.typography.headlineSmall)
        Text(
          "${nodes.size} 个 · 内置订阅 · " + if (NativeBridge.loaded) "Rust ${NativeBridge.coreVersion()}" else "Kotlin 兜底",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
    }
    Spacer(Modifier.height(8.dp))
    OutlinedTextField(
      value = query, onValueChange = { query = it },
      placeholder = { Text("搜索节点名或地址") },
      singleLine = true,
      shape = RoundedCornerShape(20.dp),
      keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
      modifier = Modifier.fillMaxWidth()
    )
    Spacer(Modifier.height(12.dp))
    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxSize()) {
      items(shown, key = { it.name + it.server }) { n ->
        Card(
          shape = RoundedCornerShape(20.dp),
          colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer),
          modifier = Modifier.fillMaxWidth().clickable { AppState.selected = n; onBack() }
        ) {
          Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
              Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(cs.primary.copy(alpha = 0.16f)),
              contentAlignment = Alignment.Center
            ) { Text(n.protocol.take(3), color = cs.primary, style = MaterialTheme.typography.labelMedium) }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
              Text(n.name, style = MaterialTheme.typography.titleSmall, maxLines = 1)
              Text(n.server, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant, maxLines = 1)
            }
            Text("›", color = cs.onSurfaceVariant)
          }
        }
      }
    }
  }
}
