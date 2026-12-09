package com.mcajun87.fluxtunnel.compose

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** 全部设置的真实存储（SharedPreferences，够用且无依赖） */
class SettingsRepo(ctx: Context) {
  private val sp = ctx.getSharedPreferences("flux.settings", Context.MODE_PRIVATE)

  var themeMode by mutableStateOf(sp.getString("theme", "跟随系统") ?: "跟随系统")
    private set
  var monet by mutableStateOf(sp.getBoolean("monet", false))
    private set
  var vpnDns by mutableStateOf(sp.getString("vpnDns", "1.1.1.1") ?: "1.1.1.1")
    private set
  var bypassLan by mutableStateOf(sp.getString("bypassLan", "绕过") ?: "绕过")
    private set
  var mtu by mutableStateOf(sp.getString("mtu", "1500") ?: "1500")
    private set
  var ipv6 by mutableStateOf(sp.getBoolean("ipv6", false))
    private set
  var localDns by mutableStateOf(sp.getBoolean("localDns", false))
    private set
  var remoteDns by mutableStateOf(sp.getString("remoteDns", "https://cloudflare-dns.com/dns-query") ?: "")
    private set
  var directDns by mutableStateOf(sp.getString("directDns", "223.5.5.5") ?: "")
    private set
  var localPort by mutableStateOf(sp.getString("localPort", "10808") ?: "10808")
    private set
  var sniffing by mutableStateOf(sp.getBoolean("sniffing", true))
    private set
  var routeOnly by mutableStateOf(sp.getBoolean("routeOnly", false))
    private set

  fun setTheme(v: String) { themeMode = v; sp.edit().putString("theme", v).apply() }
  fun setMonet(v: Boolean) { monet = v; sp.edit().putBoolean("monet", v).apply() }
  fun setVpnDns(v: String) { vpnDns = v; sp.edit().putString("vpnDns", v).apply() }
  fun setBypassLan(v: String) { bypassLan = v; sp.edit().putString("bypassLan", v).apply() }
  fun setMtu(v: String) { mtu = v; sp.edit().putString("mtu", v).apply() }
  fun setIpv6(v: Boolean) { ipv6 = v; sp.edit().putBoolean("ipv6", v).apply() }
  fun setLocalDns(v: Boolean) { localDns = v; sp.edit().putBoolean("localDns", v).apply() }
  fun setRemoteDns(v: String) { remoteDns = v; sp.edit().putString("remoteDns", v).apply() }
  fun setDirectDns(v: String) { directDns = v; sp.edit().putString("directDns", v).apply() }
  fun setLocalPort(v: String) { localPort = v; sp.edit().putString("localPort", v).apply() }
  fun setSniffing(v: Boolean) { sniffing = v; sp.edit().putBoolean("sniffing", v).apply() }
  fun setRouteOnly(v: Boolean) { routeOnly = v; sp.edit().putBoolean("routeOnly", v).apply() }
}

/** 三档下拉：点开 bottom sheet 选一个 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun <T> SelectSheet(
  title: String,
  options: List<T>,
  current: T,
  label: (T) -> String,
  onPick: (T) -> Unit
) {
  var open by remember { mutableStateOf(false) }
  val sheetState = rememberModalBottomSheetState()
  val scope = rememberCoroutineScope()
  if (open) {
    ModalBottomSheet(onDismissRequest = { open = false }, sheetState = sheetState) {
      Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(20.dp, 4.dp))
      options.forEach { opt ->
        ListItem(
          headlineContent = { Text(label(opt)) },
          trailingContent = {
            if (opt == current) RadioButton(selected = true, onClick = null) else Spacer(Modifier.size(24.dp))
          },
          modifier = Modifier.clickable {
            onPick(opt)
            scope.launch { sheetState.hide() }.invokeOnCompletion { open = false }
          }
        )
      }
      Spacer(Modifier.height(24.dp))
    }
  }
  TextButton(onClick = { open = true }) { Text(label(current)) }
}

@Composable
private fun SettingGroup(title: String, content: @Composable ColumnScope.() -> Unit) {
  Column(Modifier.padding(top = 18.dp)) {
    Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 6.dp, bottom = 8.dp))
    Card(shape = RoundedCornerShape(32.dp), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
      Column(Modifier.padding(vertical = 4.dp), content = content)
    }
  }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.RowTitle(title: String, desc: String? = null) {
  Column(Modifier.weight(1f)) {
    Text(title, style = MaterialTheme.typography.titleSmall)
    if (desc != null) Text(desc, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
  }
}

@Composable
fun SwitchRow(title: String, desc: String? = null, checked: Boolean, onChange: (Boolean) -> Unit) {
  Row(Modifier.fillMaxWidth().clickable { onChange(!checked) }.padding(horizontal = 18.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
    RowTitle(title, desc)
    Switch(checked = checked, onCheckedChange = onChange)
  }
}

@Composable
fun TextRow(title: String, value: String, desc: String? = null, numeric: Boolean = false, onSave: (String) -> Unit) {
  var editing by remember { mutableStateOf(false) }
  var draft by remember { mutableStateOf(value) }
  Row(Modifier.fillMaxWidth().clickable { draft = value; editing = true }.padding(horizontal = 18.dp, vertical = 16.dp), verticalAlignment = Alignment.CenterVertically) {
    RowTitle(title, desc)
    Text(value, color = MaterialTheme.colorScheme.primary)
  }
  if (editing) {
    AlertDialog(
      onDismissRequest = { editing = false },
      title = { Text(title) },
      text = {
        OutlinedTextField(value = draft, onValueChange = { draft = it }, singleLine = true,
          keyboardOptions = KeyboardOptions(keyboardType = if (numeric) KeyboardType.Number else KeyboardType.Text))
      },
      confirmButton = { TextButton(onClick = { if (draft.isNotBlank()) onSave(draft.trim()); editing = false }) { Text("保存") } },
      dismissButton = { TextButton(onClick = { editing = false }) { Text("取消") } }
    )
  }
}

@Composable
fun SettingsScreen(repo: SettingsRepo, onBack: () -> Unit) {
  Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("设置", style = MaterialTheme.typography.headlineSmall)
        Text("改动即时保存", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
    }

    SettingGroup("外观") {
      Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        RowTitle("主题模式", "Material 3 Expressive，深浅两套")
        SelectSheet("主题模式", listOf("跟随系统", "深色", "浅色"), repo.themeMode, { it }) { repo.setTheme(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("莫奈取色（动态取色）", "从系统壁纸取主色，Android 12+ 生效", repo.monet) { repo.setMonet(it) }
    }

    SettingGroup("VPN") {
      TextRow("VPN DNS", repo.vpnDns, "仅支持 IPv4 / IPv6 地址") { repo.setVpnDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        RowTitle("VPN 是否绕过局域网")
        SelectSheet("绕过局域网", listOf("绕过", "不绕过"), repo.bypassLan, { it }) { repo.setBypassLan(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("VPN MTU", repo.mtu, "默认 1500", numeric = true) { repo.setMtu(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("启用 IPv6", "为 VPN 接口添加 IPv6 地址和路由", repo.ipv6) { repo.setIpv6(it) }
    }

    SettingGroup("DNS 与路由") {
      SwitchRow("启用本地 DNS", "由内核处理，绕过局域网与大陆地址时建议开启", repo.localDns) { repo.setLocalDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("远程 DNS", repo.remoteDns) { repo.setRemoteDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("直连 DNS", repo.directDns, "国内解析用") { repo.setDirectDns(it) }
    }

    SettingGroup("代理与测速") {
      TextRow("本地监听端口", repo.localPort, numeric = true) { repo.setLocalPort(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("Sniffing 流量嗅探", "把域名还原给路由规则", repo.sniffing) { repo.setSniffing(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("routeOnly", "只按域名路由，不解析目标 IP", repo.routeOnly) { repo.setRouteOnly(it) }
    }

    Spacer(Modifier.height(24.dp))
  }
}
