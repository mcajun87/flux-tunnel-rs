package com.mcajun87.fluxtunnel.compose

import android.content.Context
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
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** 全部设置的真实存储（SharedPreferences，够用且无依赖） */
class SettingsRepo(ctx: Context) {
  companion object {
    const val DEFAULT_SUB =
      "https://gh-proxy.com/raw.githubusercontent.com/ripaojiedian/freenode/main/sub"
    const val DEFAULT_TEST_URL = "https://www.gstatic.com/generate_204"
    const val DEFAULT_EXIT_URL = "https://speed.cloudflare.com/meta"
  }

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
  // 真连接测试 URL：节点测速时经代理请求这个地址（照 v2rayNG 默认）
  var testUrl by mutableStateOf(sp.getString("testUrl", DEFAULT_TEST_URL) ?: DEFAULT_TEST_URL)
    private set
  // 连接信息测试网址：出口检测页请求它，需返回含 IP 的 JSON
  var exitUrl by mutableStateOf(sp.getString("exitUrl", DEFAULT_EXIT_URL) ?: DEFAULT_EXIT_URL)
    private set
  // 默认订阅源：内置节点会过期，留一个能“更新”就拉到新节点的地址
  var subUrl by mutableStateOf(sp.getString("subUrl", DEFAULT_SUB) ?: DEFAULT_SUB)
    private set
  /** 上次成功更新订阅的时间，0 表示从未更新 */
  var lastSubUpdate by mutableStateOf(sp.getLong("lastSubUpdate", 0L))
    private set
  /** 分应用代理：启用分应用 + 绕行模式（照 v2rayNG 语义，两个独立开关） */
  var appEnabled by mutableStateOf(
    sp.getBoolean("appEnabled", (sp.getString("appMode", "全部应用") ?: "全部应用") != "全部应用")
  )
    private set
  var appBypass by mutableStateOf(
    sp.getBoolean("appBypass", sp.getString("appMode", "") == "绕过选中")
  )
    private set
  var appList by mutableStateOf(sp.getStringSet("appList", emptySet())?.toSet() ?: emptySet())
    private set

  fun updateAppEnabled(v: Boolean) {
    appEnabled = v
    sp.edit().putBoolean("appEnabled", v).apply()
  }

  fun updateAppBypass(v: Boolean) {
    appBypass = v
    sp.edit().putBoolean("appBypass", v).apply()
  }

  fun replaceAppList(pkgs: Set<String>) {
    appList = pkgs
    sp.edit().putStringSet("appList", pkgs).apply()
  }

  fun updateTheme(v: String) { themeMode = v; sp.edit().putString("theme", v).apply() }
  fun updateMonet(v: Boolean) { monet = v; sp.edit().putBoolean("monet", v).apply() }
  fun updateVpnDns(v: String) { vpnDns = v; sp.edit().putString("vpnDns", v).apply() }
  fun updateBypassLan(v: String) { bypassLan = v; sp.edit().putString("bypassLan", v).apply() }
  fun updateMtu(v: String) { mtu = v; sp.edit().putString("mtu", v).apply() }
  fun updateIpv6(v: Boolean) { ipv6 = v; sp.edit().putBoolean("ipv6", v).apply() }
  fun updateLocalDns(v: Boolean) { localDns = v; sp.edit().putBoolean("localDns", v).apply() }
  fun updateRemoteDns(v: String) { remoteDns = v; sp.edit().putString("remoteDns", v).apply() }
  fun updateDirectDns(v: String) { directDns = v; sp.edit().putString("directDns", v).apply() }
  fun updateLocalPort(v: String) { localPort = v; sp.edit().putString("localPort", v).apply() }
  fun updateSniffing(v: Boolean) { sniffing = v; sp.edit().putBoolean("sniffing", v).apply() }
  fun updateRouteOnly(v: Boolean) { routeOnly = v; sp.edit().putBoolean("routeOnly", v).apply() }
  fun updateTestUrl(v: String) { testUrl = v; sp.edit().putString("testUrl", v).apply() }
  fun updateExitUrl(v: String) { exitUrl = v; sp.edit().putString("exitUrl", v).apply() }
  fun updateSubUrl(v: String) {
    subUrl = v
    lastSubUpdate = 0L
    sp.edit().putString("subUrl", v).putLong("lastSubUpdate", 0L).apply()
  }

  fun markSubUpdated() {
    val t = System.currentTimeMillis()
    lastSubUpdate = t
    sp.edit().putLong("lastSubUpdate", t).apply()
  }

  fun updateAppMode(v: String) {
    when (v) {
      "全部应用" -> { updateAppEnabled(false); updateAppBypass(false) }
      "仅代理选中" -> { updateAppEnabled(true); updateAppBypass(false) }
      "绕过选中" -> { updateAppEnabled(true); updateAppBypass(true) }
    }
    sp.edit().remove("appMode").apply()
  }

  fun toggleApp(pkg: String) {
    val s = appList.toMutableSet()
    if (!s.add(pkg)) s.remove(pkg)
    appList = s
    sp.edit().putStringSet("appList", s).apply()
  }
}

/** 下拉：点开 bottom sheet 选一个 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun androidx.compose.foundation.layout.RowScope.SelectSheet(
  label: String,
  options: List<String>,
  current: String,
  onPick: (String) -> Unit
) {
  var open by remember { mutableStateOf(false) }
  val sheetState = rememberModalBottomSheetState()
  val scope = rememberCoroutineScope()
  RowTitle(label)
  Text(
    current + " ›",
    color = MaterialTheme.colorScheme.primary,
    modifier = Modifier.clickable { open = true }.padding(start = 12.dp, top = 8.dp, bottom = 8.dp)
  )
  if (open) {
    ModalBottomSheet(onDismissRequest = { open = false }, sheetState = sheetState) {
      Column(Modifier.padding(bottom = 24.dp)) {
        Text(label, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
        options.forEach { opt ->
          Row(
            Modifier.fillMaxWidth().clickable {
              onPick(opt)
              scope.launch { sheetState.hide() }.invokeOnCompletion { open = false }
            }.padding(horizontal = 24.dp, vertical = 16.dp),
            verticalAlignment = Alignment.CenterVertically
          ) {
            Text(opt, modifier = Modifier.weight(1f))
            if (opt == current) Text("✓", color = MaterialTheme.colorScheme.primary)
          }
        }
      }
    }
  }
}

/** 文本输入：弹窗改值 */
@Composable
private fun TextRow(
  label: String,
  value: String,
  hint: String? = null,
  numeric: Boolean = false,
  shown: String? = null,
  onChange: (String) -> Unit
) {
  var open by remember { mutableStateOf(false) }
  var draft by remember { mutableStateOf(value) }
  Row(Modifier.fillMaxWidth().clickable { draft = value; open = true }.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
    RowTitle(label, hint)
    Text(
      shown ?: value,
      color = MaterialTheme.colorScheme.primary,
      maxLines = 1,
      overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
      modifier = Modifier.widthIn(max = 190.dp)
    )
  }
  if (open) {
    AlertDialog(
      onDismissRequest = { open = false },
      title = { Text(label) },
      text = {
        val fr = remember { androidx.compose.ui.focus.FocusRequester() }
        LaunchedEffect(Unit) { runCatching { fr.requestFocus() } }
        OutlinedTextField(
          value = draft,
          onValueChange = { draft = it },
          singleLine = true,
          keyboardOptions = KeyboardOptions(keyboardType = if (numeric) KeyboardType.Number else KeyboardType.Uri),
          modifier = Modifier.focusRequester(fr)
        )
      },
      confirmButton = { TextButton(onClick = { onChange(draft.trim()); open = false }) { Text("确定") } },
      dismissButton = { TextButton(onClick = { open = false }) { Text("取消") } }
    )
  }
}

@Composable
private fun SwitchRow(label: String, desc: String? = null, checked: Boolean, onChange: (Boolean) -> Unit) {
  Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
    RowTitle(label, desc)
    Switch(checked = checked, onCheckedChange = onChange)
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
private fun SettingGroup(title: String, content: @Composable ColumnScope.() -> Unit) {
  Column(Modifier.fillMaxWidth()) {
    Text(
      title,
      style = MaterialTheme.typography.labelLarge,
      color = MaterialTheme.colorScheme.onSurfaceVariant,
      modifier = Modifier.padding(start = 4.dp, top = 16.dp, bottom = 8.dp)
    )
    Card(
      shape = RoundedCornerShape(32.dp),
      colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
      modifier = Modifier.fillMaxWidth()
    ) {
      Column(Modifier.padding(horizontal = 18.dp, vertical = 6.dp), content = content)
    }
  }
}

@Composable
fun SettingsScreen(repo: SettingsRepo, onBack: () -> Unit) {
  var appsOpen by remember { mutableStateOf(false) }
  val ctxS = LocalContext.current
  val scopeS = rememberCoroutineScope()
  var subMsg by remember { mutableStateOf<String?>(null) }
  androidx.activity.compose.BackHandler(enabled = appsOpen) { appsOpen = false }
  if (appsOpen) {
    AppProxyScreen(repo) { appsOpen = false }
    return
  }
  Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp)
  ) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 8.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "返回") }
      Column(Modifier.weight(1f)) {
        Text("设置", style = MaterialTheme.typography.headlineSmall)
        Text("改动即时保存", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
    }

    SettingGroup("外观") {
      Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        SelectSheet("主题模式", listOf("跟随系统", "深色", "浅色"), repo.themeMode) { repo.updateTheme(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("莫奈取色", "从系统壁纸取主色，Android 12+ 生效", repo.monet) { repo.updateMonet(it) }
    }

    SettingGroup("VPN") {
      TextRow("DNS 解析器", repo.vpnDns, "写进内核 dns.nameserver，支持 IP 或 DoH") { repo.updateVpnDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        SelectSheet("绕过局域网", listOf("绕过", "不绕过"), repo.bypassLan) { repo.updateBypassLan(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("VPN MTU", repo.mtu, "默认 1500", numeric = true) { repo.updateMtu(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("启用 IPv6", "为 VPN 接口添加 IPv6 地址与路由", repo.ipv6) { repo.updateIpv6(it) }
    }

    SettingGroup("DNS 与路由") {
      SwitchRow("本地 DNS 监听", "开启后由内核本地解析 DNS", repo.localDns) { repo.updateLocalDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("远程 DNS", repo.remoteDns, "代理侧 DNS") { repo.updateRemoteDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("直连 DNS", repo.directDns, "未走代理的流量用这个 DNS") { repo.updateDirectDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("Sniffing 域名嗅探", "从 TLS SNI 还原目标域名", repo.sniffing) { repo.updateSniffing(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("routeOnly", "仅按路由规则改写目标，不改 hosts", repo.routeOnly) { repo.updateRouteOnly(it) }
    }

    SettingGroup("代理与测速") {
      TextRow("订阅链接", repo.subUrl, "Clash / V2Ray，留空用内置", shown = repo.subUrl.ifBlank { "未设置" }) { repo.updateSubUrl(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      Row(
        Modifier.fillMaxWidth().padding(vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically
      ) {
        Column(Modifier.weight(1f)) {
          Text("订阅更新", style = MaterialTheme.typography.bodyLarge)
          Text(
            subMsg ?: ("上次 " + fmtWhen(repo.lastSubUpdate) + " · 超过 12 小时自动更新"),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
          )
        }
        TextButton(
          onClick = {
            subMsg = "更新中…"
            scopeS.launch {
              val (ok, msg) = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                NodeStore.download(ctxS, repo.subUrl).also { if (it.first) { NodeStore.reload(ctxS); repo.markSubUpdated() } }
              }
              subMsg = (if (ok) "已更新 " else "更新失败：") + msg
            }
          }
        ) { Text("立即更新", color = MaterialTheme.colorScheme.primary) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      Row(
        Modifier.fillMaxWidth().padding(vertical = 14.dp).clickable { appsOpen = true },
        verticalAlignment = Alignment.CenterVertically
      ) {
        Column(Modifier.weight(1f)) {
          Text("分应用代理", style = MaterialTheme.typography.bodyLarge)
          Text(
            (if (!repo.appEnabled) "全部应用" else if (repo.appBypass) "绕行模式" else "常规模式") +
              (if (repo.appList.isEmpty()) "" else " · 已选 ${repo.appList.size} 个"),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
          )
        }
        Text("›", style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("本地监听端口", repo.localPort, "默认 10808", numeric = true) { repo.updateLocalPort(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("真连接测试 URL", repo.testUrl, "节点测速经代理请求此地址，返回 2xx 才算可用") { repo.updateTestUrl(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("连接信息测试网址", repo.exitUrl, "出口检测请求此地址，需返回含 IP 的 JSON") { repo.updateExitUrl(it) }
    }

    Spacer(Modifier.height(24.dp))
  }
}

/** 上次更新时间的人话版本 */
private fun fmtWhen(ts: Long): String {
  if (ts <= 0L) return "从未更新"
  return java.text.SimpleDateFormat("MM-dd HH:mm", java.util.Locale.getDefault()).format(java.util.Date(ts))
}