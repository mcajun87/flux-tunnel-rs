package com.mcajun87.fluxtunnel.compose

import android.content.pm.PackageManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private data class AppEntry(val pkg: String, val label: String)

/**
 * 分应用代理：决定哪些应用的流量进 tun。
 * 真实写入 VpnService.Builder（允许列表 / 绕过列表），不是装饰开关。
 */
@Composable
fun AppProxyScreen(repo: SettingsRepo, onBack: () -> Unit) {
  val ctx = LocalContext.current
  val cs = MaterialTheme.colorScheme
  val apps = remember {
    val pm = ctx.packageManager
    pm.getInstalledApplications(PackageManager.GET_META_DATA)
      .asSequence()
      .filter { it.packageName != ctx.packageName }
      .filter { pm.getLaunchIntentForPackage(it.packageName) != null }
      .map { AppEntry(it.packageName, pm.getApplicationLabel(it).toString()) }
      .sortedBy { it.label.lowercase() }
      .toList()
  }
  var query by remember { mutableStateOf("") }
  val shown = remember(query, apps) {
    if (query.isBlank()) apps else apps.filter { it.label.contains(query, true) || it.pkg.contains(query, true) }
  }

  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 8.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("分应用代理", style = MaterialTheme.typography.headlineSmall)
        Text(
          "共 ${apps.size} 个可启动应用 · 已选 ${repo.appList.size}",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
    }
    Spacer(Modifier.height(4.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
      listOf("全部应用", "仅代理选中", "绕过选中").forEach { m ->
        FilterChip(
          selected = repo.appMode == m,
          onClick = { repo.updateAppMode(m) },
          label = { Text(m) }
        )
      }
    }
    Spacer(Modifier.height(6.dp))
    Text(
      when (repo.appMode) {
        "仅代理选中" -> if (repo.appList.isEmpty()) "还没选应用：现在等于全部应用都走，选中后只代理这些" else "只有选中的应用走代理，其他直连"
        "绕过选中" -> if (repo.appList.isEmpty()) "还没选应用：现在等于全部应用都走" else "选中的应用直连，其他走代理"
        else -> "全部应用都从隧道走（内核自身已自动排除）"
      },
      style = MaterialTheme.typography.bodySmall,
      color = cs.onSurfaceVariant
    )
    Spacer(Modifier.height(8.dp))
    OutlinedTextField(
      value = query, onValueChange = { query = it },
      placeholder = { Text("搜索应用名或包名") },
      singleLine = true,
      modifier = Modifier.fillMaxWidth()
    )
    Spacer(Modifier.height(8.dp))
    LazyColumn(Modifier.fillMaxSize()) {
      items(shown, key = { it.pkg }) { app ->
        val checked = repo.appList.contains(app.pkg)
        Row(
          Modifier.fillMaxWidth().padding(vertical = 2.dp),
          verticalAlignment = Alignment.CenterVertically
        ) {
          Checkbox(
            checked = checked,
            onCheckedChange = { repo.toggleApp(app.pkg) },
            enabled = repo.appMode != "全部应用"
          )
          Column(Modifier.weight(1f)) {
            Text(app.label, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
              app.pkg, style = MaterialTheme.typography.labelSmall, color = cs.onSurfaceVariant,
              maxLines = 1, overflow = TextOverflow.Ellipsis
            )
          }
          Spacer(Modifier.width(4.dp))
        }
        HorizontalDivider(color = cs.outlineVariant)
      }
    }
  }
}
