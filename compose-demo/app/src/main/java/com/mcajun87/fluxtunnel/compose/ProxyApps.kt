package com.mcajun87.fluxtunnel.compose

import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private data class AppEntry(val pkg: String, val label: String, val icon: Bitmap?)

/**
 * 分应用代理：照 v2rayNG 的两开关语义
 * - 启用分应用：关 = 全部应用走代理
 * - 绕行模式：开 = 勾选的直连、其余走代理；关 = 勾选的走代理、其余直连
 * 真实写入 VpnService.Builder 的 allowed / disallowed 列表。
 */
@Composable
fun AppProxyScreen(repo: SettingsRepo, onBack: () -> Unit) {
  val ctx = LocalContext.current
  val cs = MaterialTheme.colorScheme
  val cb = androidx.compose.ui.platform.LocalClipboardManager.current
  var menuOpen by remember { mutableStateOf(false) }
  var infoOpen by remember { mutableStateOf(false) }
  var msg by remember { mutableStateOf<String?>(null) }
  var query by remember { mutableStateOf("") }

  val apps = remember {
    val pm = ctx.packageManager
    pm.getInstalledApplications(PackageManager.GET_META_DATA)
      .asSequence()
      .filter { it.packageName != ctx.packageName }
      .filter { pm.getLaunchIntentForPackage(it.packageName) != null }
      .map { info ->
        val icon = runCatching {
          val d = pm.getApplicationIcon(info)
          val px = (48 * ctx.resources.displayMetrics.density).toInt().coerceAtLeast(48)
          val bmp = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
          val canvas = Canvas(bmp)
          d.setBounds(0, 0, px, px)
          d.draw(canvas)
          bmp
        }.getOrNull()
        AppEntry(info.packageName, pm.getApplicationLabel(info).toString(), icon)
      }
      .sortedBy { it.label.lowercase() }
      .toList()
  }
  val allPkgs = remember(apps) { apps.map { it.pkg }.toSet() }
  val shown = remember(query, apps) {
    if (query.isBlank()) apps
    else apps.filter { it.label.contains(query, true) || it.pkg.contains(query, true) }
  }

  Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 8.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("分应用设置", style = MaterialTheme.typography.headlineSmall)
        Text(
          "共 ${apps.size} 个可启动应用 · 已选 ${repo.appList.size}",
          style = MaterialTheme.typography.bodySmall,
          color = cs.onSurfaceVariant
        )
      }
      IconButton(onClick = { infoOpen = true }) { Icon(Icons.Filled.Info, contentDescription = "说明") }
      Column(horizontalAlignment = Alignment.End) {
        IconButton(onClick = { menuOpen = true }) { Icon(Icons.Filled.MoreVert, contentDescription = "更多") }
        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
          DropdownMenuItem(
            text = { Text("全选") },
            onClick = { menuOpen = false; repo.replaceAppList(allPkgs); msg = "已选中全部 ${allPkgs.size} 个" }
          )
          DropdownMenuItem(
            text = { Text("反选") },
            onClick = { menuOpen = false; repo.replaceAppList(allPkgs - repo.appList); msg = "已反选" }
          )
          DropdownMenuItem(
            text = { Text("从剪贴板导入") },
            onClick = {
              menuOpen = false
              val text = cb.getText()?.text.orEmpty()
              val picked = text.split('\n', ',', ' ', '\t').map { it.trim() }.filter { it.contains('.') }.toSet()
              val hit = picked.intersect(allPkgs)
              if (hit.isEmpty()) msg = "剪贴板里没有匹配的包名" else {
                repo.replaceAppList(repo.appList + hit)
                msg = "已导入 ${hit.size} 个"
              }
            }
          )
          DropdownMenuItem(
            text = { Text("导出至剪贴板") },
            onClick = {
              menuOpen = false
              if (repo.appList.isEmpty()) msg = "没有已选应用" else {
                cb.setText(androidx.compose.ui.text.AnnotatedString(repo.appList.sorted().joinToString("\n")))
                msg = "已复制 ${repo.appList.size} 个包名"
              }
            }
          )
        }
      }
    }

    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
      Text("启用分应用", style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
      Switch(checked = repo.appEnabled, onCheckedChange = { repo.updateAppEnabled(it) })
    }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
      Text(
        "绕行模式",
        style = MaterialTheme.typography.bodyLarge,
        color = if (repo.appEnabled) cs.onSurface else cs.onSurfaceVariant,
        modifier = Modifier.weight(1f)
      )
      Switch(checked = repo.appBypass, enabled = repo.appEnabled, onCheckedChange = { repo.updateAppBypass(it) })
    }
    Text(
      when {
        !repo.appEnabled -> "全部应用都从隧道走（内核自身已自动排除）"
        repo.appBypass && repo.appList.isEmpty() -> "绕行模式：还没勾应用，等于全部走代理"
        repo.appBypass -> "勾选的 ${repo.appList.size} 个应用直连，其余走代理"
        repo.appList.isEmpty() -> "常规模式：还没勾应用，等于全部直连（不会有应用走代理）"
        else -> "勾选的 ${repo.appList.size} 个应用走代理，其余直连"
      },
      style = MaterialTheme.typography.bodySmall,
      color = cs.onSurfaceVariant
    )
    if (msg != null) {
      Text(msg!!, style = MaterialTheme.typography.labelMedium, color = cs.primary)
    }
    Spacer(Modifier.height(6.dp))
    OutlinedTextField(
      value = query, onValueChange = { query = it },
      placeholder = { Text("搜索应用名或包名") },
      singleLine = true,
      shape = RoundedCornerShape(20.dp),
      modifier = Modifier.fillMaxWidth()
    )
    Spacer(Modifier.height(6.dp))
    LazyColumn(Modifier.fillMaxSize()) {
      items(shown, key = { it.pkg }) { app ->
        val checked = repo.appList.contains(app.pkg)
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
          if (app.icon != null) {
            Image(
              bitmap = app.icon.asImageBitmap(),
              contentDescription = null,
              modifier = Modifier.size(36.dp).padding(end = 10.dp)
            )
          } else {
            Spacer(Modifier.width(46.dp))
          }
          Column(Modifier.weight(1f)) {
            Text(app.label, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
              app.pkg, style = MaterialTheme.typography.labelSmall, color = cs.onSurfaceVariant,
              maxLines = 1, overflow = TextOverflow.Ellipsis
            )
          }
          Checkbox(checked = checked, onCheckedChange = { repo.toggleApp(app.pkg) })
        }
        HorizontalDivider(color = cs.outlineVariant)
      }
    }
  }

  if (infoOpen) {
    AlertDialog(
      onDismissRequest = { infoOpen = false },
      confirmButton = { TextButton(onClick = { infoOpen = false }) { Text("确定") } },
      text = {
        Text(
          "常规：勾选的应用使用代理，未勾选的应用直连；\n" +
            "绕行模式：勾选的应用直连，未勾选的应用使用代理。\n" +
            "右上角菜单里可全选 / 反选 / 从剪贴板导入 / 导出至剪贴板。"
        )
      }
    )
  }
}
