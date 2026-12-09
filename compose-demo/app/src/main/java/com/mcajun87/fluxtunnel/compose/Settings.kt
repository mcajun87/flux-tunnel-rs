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

/** 鍏ㄩ儴璁剧疆鐨勭湡瀹炲瓨鍌紙SharedPreferences锛屽鐢ㄤ笖鏃犱緷璧栵級 */
class SettingsRepo(ctx: Context) {
  private val sp = ctx.getSharedPreferences("flux.settings", Context.MODE_PRIVATE)

  var themeMode by mutableStateOf(sp.getString("theme", "璺熼殢绯荤粺") ?: "璺熼殢绯荤粺")
    private set
  var monet by mutableStateOf(sp.getBoolean("monet", false))
    private set
  var vpnDns by mutableStateOf(sp.getString("vpnDns", "1.1.1.1") ?: "1.1.1.1")
    private set
  var bypassLan by mutableStateOf(sp.getString("bypassLan", "缁曡繃") ?: "缁曡繃")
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
}

/** 涓夋。涓嬫媺锛氱偣寮€ bottom sheet 閫変竴涓?*/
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
      confirmButton = { TextButton(onClick = { if (draft.isNotBlank()) onSave(draft.trim()); editing = false }) { Text("淇濆瓨") } },
      dismissButton = { TextButton(onClick = { editing = false }) { Text("鍙栨秷") } }
    )
  }
}

@Composable
fun SettingsScreen(repo: SettingsRepo, onBack: () -> Unit) {
  Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
      IconButton(onClick = onBack) { Icon(Icons.Filled.ArrowBack, contentDescription = "杩斿洖") }
      Column(Modifier.weight(1f)) {
        Text("璁剧疆", style = MaterialTheme.typography.headlineSmall)
        Text("鏀瑰姩鍗虫椂淇濆瓨", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
    }

    SettingGroup("澶栬") {
      Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        RowTitle("涓婚妯″紡", "Material 3 Expressive锛屾繁娴呬袱濂?)
        SelectSheet("涓婚妯″紡", listOf("璺熼殢绯荤粺", "娣辫壊", "娴呰壊"), repo.themeMode, { it }) { repo.setTheme(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("鑾鍙栬壊锛堝姩鎬佸彇鑹诧級", "浠庣郴缁熷绾稿彇涓昏壊锛孉ndroid 12+ 鐢熸晥", repo.monet) { repo.updateMonet(it) }
    }

    SettingGroup("VPN") {
      TextRow("VPN DNS", repo.vpnDns, "浠呮敮鎸?IPv4 / IPv6 鍦板潃") { repo.updateVpnDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        RowTitle("VPN 鏄惁缁曡繃灞€鍩熺綉")
        SelectSheet("缁曡繃灞€鍩熺綉", listOf("缁曡繃", "涓嶇粫杩?), repo.bypassLan, { it }) { repo.updateBypassLan(it) }
      }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("VPN MTU", repo.mtu, "榛樿 1500", numeric = true) { repo.updateMtu(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("鍚敤 IPv6", "涓?VPN 鎺ュ彛娣诲姞 IPv6 鍦板潃鍜岃矾鐢?, repo.ipv6) { repo.updateIpv6(it) }
    }

    SettingGroup("DNS 涓庤矾鐢?) {
      SwitchRow("鍚敤鏈湴 DNS", "鐢卞唴鏍稿鐞嗭紝缁曡繃灞€鍩熺綉涓庡ぇ闄嗗湴鍧€鏃跺缓璁紑鍚?, repo.localDns) { repo.updateLocalDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("杩滅▼ DNS", repo.remoteDns) { repo.updateRemoteDns(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      TextRow("鐩磋繛 DNS", repo.directDns, "鍥藉唴瑙ｆ瀽鐢?) { repo.updateDirectDns(it) }
    }

    SettingGroup("浠ｇ悊涓庢祴閫?) {
      TextRow("鏈湴鐩戝惉绔彛", repo.localPort, numeric = true) { repo.updateLocalPort(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("Sniffing 娴侀噺鍡呮帰", "鎶婂煙鍚嶈繕鍘熺粰璺敱瑙勫垯", repo.sniffing) { repo.updateSniffing(it) }
      HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
      SwitchRow("routeOnly", "鍙寜鍩熷悕璺敱锛屼笉瑙ｆ瀽鐩爣 IP", repo.routeOnly) { repo.updateRouteOnly(it) }
    }

    Spacer(Modifier.height(24.dp))
  }
}
