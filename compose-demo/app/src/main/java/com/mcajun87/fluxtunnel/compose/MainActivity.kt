package com.mcajun87.fluxtunnel.compose

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.VpnService
import androidx.compose.ui.text.style.TextOverflow
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.clickable
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.List
import androidx.compose.material.icons.filled.Handyman
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** M3 Expressive 形状：大圆角 + 全圆段 */
val CardShape: Shape = RoundedCornerShape(32.dp)
val InnerShape: Shape = RoundedCornerShape(20.dp)
val PillShape: Shape = RoundedCornerShape(100)

class MainActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    setContent {
      val ctx = LocalContext.current
      val repo = remember { SettingsRepo(ctx) }
      val systemDark = androidx.compose.foundation.isSystemInDarkTheme()
      val dark = when (repo.themeMode) {
        "深色" -> true
        "浅色" -> false
        else -> systemDark
      }
      val scheme = remember(dark, repo.monet, ctx) { fluxScheme(ctx, dark, repo.monet) }
      androidx.compose.runtime.SideEffect {
        val c = androidx.core.view.WindowCompat.getInsetsController(window, window.decorView)
        c.isAppearanceLightStatusBars = !dark
        c.isAppearanceLightNavigationBars = !dark
      }
      MaterialTheme(
        colorScheme = scheme,
        shapes = Shapes(
          extraSmall = RoundedCornerShape(10.dp),
          small = RoundedCornerShape(16.dp),
          medium = RoundedCornerShape(20.dp),
          large = RoundedCornerShape(28.dp),
          extraLarge = RoundedCornerShape(32.dp)
        ),
        typography = fluxTypography()
      ) { Home(repo) }
    }
  }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Home(repo: SettingsRepo) {
  var tab by remember { mutableIntStateOf(0) }
  var running by remember { mutableStateOf(false) }
  var nodesOpen by remember { mutableStateOf(false) }
  var settingsOpen by remember { mutableStateOf(false) }
  var aboutOpen by remember { mutableStateOf(false) }
  var connsOpen by remember { mutableStateOf(false) }
  var exitOpen by remember { mutableStateOf(false) }
  val cs0 = MaterialTheme.colorScheme
  // 订阅自动更新：超过 12 小时没更新过就在后台拉一次（节点会过期，不能等用户手点）
  val appCtx = androidx.compose.ui.platform.LocalContext.current
  LaunchedEffect(Unit) {
    val due = System.currentTimeMillis() - repo.lastSubUpdate > 12L * 3600 * 1000
    if (repo.subUrl.isBlank() || !due) return@LaunchedEffect
    withContext(Dispatchers.IO) {
      val (ok, _) = NodeStore.download(appCtx, repo.subUrl)
      if (ok) {
        NodeStore.reload(appCtx)
        repo.markSubUpdated()
      }
    }
  }
  // 系统返回键先退子页面，不要直接退出 App
  androidx.activity.compose.BackHandler(enabled = nodesOpen || settingsOpen || aboutOpen || connsOpen || exitOpen) {
    when {
      aboutOpen -> aboutOpen = false
      nodesOpen -> nodesOpen = false
      connsOpen -> connsOpen = false
      exitOpen -> exitOpen = false
      else -> settingsOpen = false
    }
  }
  val bg by androidx.compose.animation.animateColorAsState(
    when (tab) {
      0 -> cs0.surface
      1 -> cs0.surfaceContainerLowest
      else -> cs0.surfaceContainerLow
    },
    label = "tabBg"
  )
  Scaffold(
    containerColor = bg,
    bottomBar = {
      if (!nodesOpen && !settingsOpen && !connsOpen && !exitOpen)
        NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        listOf(
          Triple("仪表盘", Icons.Filled.Dashboard, 0),
          Triple("配置", Icons.Filled.List, 1),
          Triple("工具", Icons.Filled.Handyman, 2)
        ).forEach { (label, icon, idx) ->
          NavigationBarItem(
            selected = tab == idx,
            onClick = { tab = idx },
            icon = { Icon(icon, contentDescription = label) },
            label = { Text(label) }
          )
        }
      }
    }
  ) { pad ->
    Column(Modifier.padding(pad).fillMaxSize().padding(horizontal = 16.dp)) {
      if (connsOpen) {
        ConnectionsScreen { connsOpen = false }
      } else if (exitOpen) {
        ExitScreen { exitOpen = false }
      } else if (nodesOpen) {
        NodesScreen { nodesOpen = false }
      } else if (settingsOpen) {
        SettingsScreen(repo) { settingsOpen = false }
      } else when (tab) {
        0 -> Dashboard(repo)
        1 -> Profiles(repo)
        else -> Tools(
          repo = repo,
          onOpenNodes = { nodesOpen = true },
          onOpenSettings = { settingsOpen = true },
          onOpenConns = { connsOpen = true },
          onExit = { exitOpen = true },
          onAbout = { aboutOpen = true }
        )
      }
      if (aboutOpen) AboutDialog { aboutOpen = false }
    }
  }
}

@Composable
fun Dashboard(repo: SettingsRepo) {
  val cs = MaterialTheme.colorScheme
  val ctx = LocalContext.current
  val scope = rememberCoroutineScope()
  var hint by remember { mutableStateOf<String?>(null) }
  var deadHint by remember { mutableStateOf<String?>(null) }
  LaunchedEffect(Unit) { Engine.refresh(ctx) }

  // 隧道在跑就每秒刷一次真实上下行
  LaunchedEffect(Tunnel.active) {
    if (Tunnel.active) hint = null
    var noDown = 0
    while (Tunnel.active) {
      Tunnel.tick()
      // 接管了却一直收不到数据 = 节点只连不转发，如实说出来，别假装在跑
      if (Tunnel.downBytes == 0L) {
        noDown++
        if (noDown == 12) deadHint = "已接管但 12s 没有下行数据：这个节点连不通，去「节点」换一个"
      } else {
        noDown = 0
        deadHint = null
      }
      delay(1000)
    }
    deadHint = null
  }
  // 运行时长：内核一启动就每秒刷新（即使隧道还没接管也能看到）
  var upTick by remember { mutableLongStateOf(0L) }
  val up = fmtDur(if (upTick > 0 && Engine.startedAt > 0) upTick - Engine.startedAt else 0)
  LaunchedEffect(Engine.running) {
    while (Engine.running) {
      upTick = System.currentTimeMillis()
      delay(1000)
    }
  }

  fun launchVpn() {
    val mtu = repo.mtu.toIntOrNull()?.coerceIn(1280, 9000) ?: 1500
    val dns = repo.vpnDns.ifBlank { "1.1.1.1" }
    hint = "建立隧道…"
    FluxVpnService.start(ctx, Engine.port, mtu, dns)
  }

  val permLauncher = rememberLauncherForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { res ->
    if (res.resultCode == Activity.RESULT_OK) launchVpn() else hint = "VPN 授权被拒绝"
  }

  fun stopAll() {
    Tunnel.stop()
    FluxVpnService.stop(ctx)
    Engine.stop()
    hint = null
  }

  fun toggle() {
    if (Tunnel.active || Engine.running) {
      stopAll()
      return
    }
    val node = AppState.selected
    if (node == null) {
      hint = "先在「工具 → 节点」里挑一个节点"
      return
    }
    if (!Engine.coreFound) {
      hint = "APK 里没有内核二进制（libmihomo.so）"
      return
    }
    if (!Tunnel.available) {
      hint = "APK 里没有隧道库（libflux_tun.so）"
      return
    }
    Engine.port = repo.localPort.toIntOrNull()?.coerceIn(1024, 65535) ?: 10808
    hint = "启动内核…"
    scope.launch {
      val ok = withContext(Dispatchers.IO) {
        var good = false
        Engine.start(ctx, node) { res, msg ->
          good = res
          hint = msg
        }
        good
      }
      if (!ok) return@launch
      val prep = VpnService.prepare(ctx)
      if (prep != null) {
        hint = "请授权 VPN 连接"
        permLauncher.launch(prep)
      } else {
        launchVpn()
      }
    }
  }

  Spacer(Modifier.height(8.dp))
  Text("仪表盘", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  Card(
    shape = CardShape,
    colors = CardDefaults.cardColors(containerColor = Color.Transparent),
    modifier = Modifier.fillMaxWidth().background(
      Brush.linearGradient(
        listOf(cs.primaryContainer.copy(alpha = 0.42f), cs.surfaceContainer, cs.tertiaryContainer.copy(alpha = 0.20f))
      ),
      CardShape
    )
  ) {
    Column(Modifier.padding(18.dp)) {
      StatusPill(
        when {
          Tunnel.active -> "已接管 " + up
          Engine.busy -> "启动中"
          Engine.running -> "已就绪 " + up
          else -> "未运行"
        },
        Tunnel.active || Engine.running
      )
      Spacer(Modifier.height(14.dp))
      Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(cs.primary.copy(alpha = 0.18f)), contentAlignment = Alignment.Center) {
          Text(AppState.selected?.protocol?.take(2) ?: "—", color = cs.primary, fontWeight = FontWeight.Bold)
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
          Text(AppState.selected?.name ?: "未选择节点", style = MaterialTheme.typography.titleMedium, maxLines = 1)
          Text(
            hint ?: deadHint ?: Tunnel.error ?: when {
              AppState.selected == null -> "点开「节点」挑一个开始"
              Tunnel.active -> "SOCKS ${Engine.port} · 下行 ${fmtBytes(Tunnel.downRate)}/s"
              Engine.running -> "${AppState.selected!!.protocol} · ${AppState.selected!!.server}:${AppState.selected!!.port}"
              else -> "${AppState.selected!!.protocol} · ${AppState.selected!!.server}:${AppState.selected!!.port}"
            },
            style = MaterialTheme.typography.bodySmall,
            color = if (Tunnel.error != null) cs.error else cs.onSurfaceVariant,
            maxLines = if (hint != null) 2 else 1,
            overflow = TextOverflow.Ellipsis
          )
        }
        CirclePlay(Tunnel.active || Engine.running, ::toggle)
      }
    }
  }
  Spacer(Modifier.height(12.dp))
  Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
    SpeedCard("上传", "${fmtBytes(Tunnel.upRate)}/s", fmtBytes(Tunnel.upBytes), Modifier.weight(1f), accentSecondary())
    SpeedCard("下载", "${fmtBytes(Tunnel.downRate)}/s", fmtBytes(Tunnel.downBytes), Modifier.weight(1f), accentPrimary())
  }
  Spacer(Modifier.height(12.dp))
  var outMode by remember { mutableStateOf(0) }
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      Text("出站模式", style = MaterialTheme.typography.titleMedium)
      Spacer(Modifier.height(12.dp))
      Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("规则", "全局", "直连").forEachIndexed { i, label ->
          val selected = i == outMode
          Box(
            Modifier.weight(1f).height(46.dp).clip(InnerShape)
              .background(if (selected) cs.secondaryContainer else cs.surfaceContainerHigh)
              .clickable {
                outMode = i
                scope.launch(Dispatchers.IO) {
                  val ok = Controller.patchMode(listOf("rule", "global", "direct")[i])
                  if (!ok && !Engine.running) withContext(Dispatchers.Main) { hint = "内核没运行，模式暂不会生效" }
                }
              },
            contentAlignment = Alignment.Center
          ) {
            Text(label, color = if (selected) cs.onSecondaryContainer else cs.onSurfaceVariant, fontWeight = FontWeight.Medium)
          }
        }
      }
    }
  }
  Spacer(Modifier.height(12.dp))
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(cs.primary.copy(alpha = 0.15f)), contentAlignment = Alignment.Center) {
          Text("内", color = cs.primary)
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
          val custom = NodeStore.hasCustom(ctx)
          Text(if (custom) "自定义订阅" else "内置订阅", style = MaterialTheme.typography.titleMedium)
          Text(
            "${NodeStore.load(ctx).size} 个节点 · " +
              if (custom) "远程订阅 · ${if (Engine.coreFound) "内核就绪" else "内核缺失"}"
              else "随包下发 · ${if (Tunnel.available) "隧道库就绪" else "隧道库缺失"}",
            style = MaterialTheme.typography.bodySmall,
            color = cs.onSurfaceVariant,
            maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
          )
        }
        Spacer(Modifier.width(8.dp))
        Text("更新", color = cs.primary, fontWeight = FontWeight.Medium, modifier = Modifier.clickable {
          scope.launch(Dispatchers.IO) {
            val msg = if (repo.subUrl.isBlank()) {
              "已重新解析 ${NodeStore.reload(ctx).size} 个节点"
            } else {
              val (ok, m) = NodeStore.download(ctx, repo.subUrl)
              if (ok) NodeStore.reload(ctx)
              m
            }
            withContext(Dispatchers.Main) { hint = msg }
          }
        })
      }
    }
  }
  Spacer(Modifier.height(16.dp))
}

fun fmtDur(ms: Long): String {
  val sec = (ms / 1000).coerceAtLeast(0)
  val h = sec / 3600
  val m = (sec % 3600) / 60
  val s = sec % 60
  return if (h > 0) String.format(java.util.Locale.US, "%d:%02d:%02d", h, m, s)
  else String.format(java.util.Locale.US, "%02d:%02d", m, s)
}

fun fmtBytes(b: Long): String {
  if (b < 1024) return "$b B"
  val unit = arrayOf("KB", "MB", "GB", "TB")
  var v = b.toDouble() / 1024.0
  var i = 0
  while (v >= 1024.0 && i < unit.size - 1) {
    v /= 1024.0
    i++
  }
  return String.format(java.util.Locale.US, "%.1f %s", v, unit[i])
}

@Composable
fun CirclePlay(running: Boolean, onToggle: () -> Unit) {
  val cs = MaterialTheme.colorScheme
  val source = remember { MutableInteractionSource() }
  val pressed by source.collectIsPressedAsState()
  val scale by animateFloatAsState(
    targetValue = if (pressed) 0.88f else 1f,
    animationSpec = spring(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessLow)
  )
  Box(
    Modifier.size(64.dp).scale(scale)
      .clip(PillShape)
      .background(if (running) cs.primary else cs.surfaceContainerHighest)
      .clickable(interactionSource = source, indication = null, onClick = onToggle),
    contentAlignment = Alignment.Center
  ) {
    Icon(
      if (running) Icons.Filled.Stop else Icons.Filled.PlayArrow,
      contentDescription = null,
      tint = if (running) cs.onPrimary else cs.onSurfaceVariant
    )
  }
}

@Composable
fun StatusPill(text: String, on: Boolean) {
  val cs = MaterialTheme.colorScheme
  Row(
    Modifier.clip(PillShape).background(if (on) cs.primary.copy(alpha = 0.16f) else cs.surfaceContainerHigh)
      .padding(horizontal = 12.dp, vertical = 6.dp),
    verticalAlignment = Alignment.CenterVertically
  ) {
    Box(Modifier.size(7.dp).clip(PillShape).background(if (on) cs.primary else cs.outline))
    Spacer(Modifier.width(8.dp))
    Text(text, style = MaterialTheme.typography.labelMedium, color = if (on) cs.primary else cs.onSurfaceVariant)
  }
}

@Composable
fun SpeedCard(
  title: String,
  rate: String,
  total: String,
  modifier: Modifier = Modifier,
  accent: Accent = accentPrimary()
) {
  val cs = MaterialTheme.colorScheme
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = accent.container), modifier = modifier) {
    Column(Modifier.padding(16.dp)) {
      Text(title, style = MaterialTheme.typography.labelLarge, color = accent.onContainer.copy(alpha = 0.72f))
      Spacer(Modifier.height(10.dp))
      Text(rate, style = MaterialTheme.typography.titleLarge, color = accent.onContainer)
      Spacer(Modifier.height(2.dp))
      Text("累计 $total", style = MaterialTheme.typography.bodySmall, color = accent.onContainer.copy(alpha = 0.66f))
    }
  }
}

@Composable
fun Profiles(repo: SettingsRepo) {
  val cs = MaterialTheme.colorScheme
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val scope = rememberCoroutineScope()
  var count by remember { mutableStateOf(NodeStore.load(ctx).size) }
  var parsed by remember { mutableStateOf<String?>(null) }
  var custom by remember { mutableStateOf(NodeStore.hasCustom(ctx)) }
  Spacer(Modifier.height(8.dp))
  Text("配置", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(cs.tertiaryContainer), contentAlignment = Alignment.Center) {
          Text("内", color = cs.onTertiaryContainer)
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
          Text(if (custom) "自定义订阅" else "内置订阅", style = MaterialTheme.typography.titleMedium)
          Text(
            parsed ?: if (custom) "远程订阅 · $count 节点" else "内置 · 随包下发 · $count 节点",
            style = MaterialTheme.typography.bodySmall,
            color = cs.onSurfaceVariant,
            maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
          )
        }
        Spacer(Modifier.width(8.dp))
        Text("更新", color = cs.tertiary, fontWeight = FontWeight.Medium, modifier = Modifier.clickable {
          scope.launch(Dispatchers.IO) {
            val msg = if (repo.subUrl.isBlank()) {
              "已重新解析 ${NodeStore.reload(ctx).size} 个节点"
            } else {
              val (ok, m) = NodeStore.download(ctx, repo.subUrl)
              if (ok) NodeStore.reload(ctx)
              m
            }
            withContext(Dispatchers.Main) {
              val n = NodeStore.load(ctx).size
              count = n
              custom = NodeStore.hasCustom(ctx)
              parsed = msg
            }
          }
        })
      }
    }
  }
  Spacer(Modifier.height(12.dp))
  var mode by remember { mutableStateOf("—") }
  var port by remember { mutableStateOf("—") }
  var ruleCount by remember { mutableStateOf(0) }
  var rules by remember { mutableStateOf<List<String>>(emptyList()) }
  var live by remember { mutableStateOf(false) }
  LaunchedEffect(Engine.running) {
    while (Engine.running) {
      val snap = withContext(Dispatchers.IO) {
        val cfg = Controller.getJson("/configs")
        val rl = Controller.getJson("/rules")
        val m = cfg?.optString("mode", "")?.takeIf { it.isNotEmpty() } ?: ""
        val p = cfg?.opt("mixed-port")?.toString()?.takeIf { it != "null" } ?: ""
        val arr = rl?.optJSONArray("rules")
        val list = ArrayList<String>()
        if (arr != null) {
          for (i in 0 until minOf(arr.length(), 3)) {
            val o = arr.optJSONObject(i) ?: continue
            val t = o.optString("type", "")
            val p = o.optString("payload", "")
            list.add(listOf(t, p).filter { it.isNotEmpty() }.joinToString(", "))
          }
        }
        Triple(m, p, list to (arr?.length() ?: 0))
      }
      withContext(Dispatchers.Main) {
        mode = when (snap.first) {
          "rule" -> "规则"
          "global" -> "全局"
          "direct" -> "直连"
          "script" -> "脚本"
          else -> snap.first
        }
        port = snap.second.ifEmpty { "—" }
        ruleCount = snap.third.second
        rules = snap.third.first
        live = snap.first.isNotEmpty()
      }
      delay(2000)
    }
    if (!Engine.running) live = false
  }
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer)) {
    Column(Modifier.padding(18.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Text("内核实况", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        Text(
          if (live) "实时" else "离线",
          style = MaterialTheme.typography.labelSmall,
          color = if (live) cs.primary else cs.onSurfaceVariant
        )
      }
      Spacer(Modifier.height(10.dp))
      Row {
        listOf("模式" to mode, "混合端口" to port, "规则" to "$ruleCount 条").forEach { (k, v) ->
          Column(Modifier.weight(1f)) {
            Text(k, style = MaterialTheme.typography.labelSmall, color = cs.onSurfaceVariant)
            Text(v, style = MaterialTheme.typography.titleSmall)
          }
        }
      }
      if (rules.isNotEmpty()) {
        Spacer(Modifier.height(12.dp))
        rules.forEach { r ->
          Text(r, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant, maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
      } else {
        Spacer(Modifier.height(8.dp))
        Text(
          if (live) "暂无规则" else "启动内核后这里显示模式、端口与规则表",
          style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant
        )
      }
    }
  }
  Spacer(Modifier.height(12.dp))
}

@Composable
fun Tools(repo: SettingsRepo, onOpenNodes: () -> Unit = {}, onOpenSettings: () -> Unit = {}, onOpenConns: () -> Unit = {}, onExit: () -> Unit = {}, onAbout: () -> Unit = {}) {
  val cs = MaterialTheme.colorScheme
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val count = remember { NodeStore.load(ctx).size }
  Spacer(Modifier.height(8.dp))
  Text("工具", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  RowsCard(
    rows = listOf(
      "节点" to "$count 个 · ${AppState.selected?.name ?: "未选择"}",
      "连接" to if (Engine.running) "实时连接数 · 2s 刷新" else "内核未运行",
      "出口检测" to if (Engine.running) "看当前出口 IP 与地区" else "启动后可用"
    ),
    badges = listOf("N", "C", "E"),
    accents = listOf(accentSecondary(), accentPrimary(), accentTertiary()),
    onClick = { idx ->
      when (idx) {
        0 -> onOpenNodes()
        1 -> onOpenConns()
        else -> onExit()
      }
    }
  )
  Spacer(Modifier.height(12.dp))
  Text("设置", style = MaterialTheme.typography.labelLarge, color = cs.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
  val ver = remember {
    runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?"
  }
  RowsCard(
    rows = listOf(
      "全部设置" to "外观 · 代理 · DNS · 路由",
      "关于" to "$ver · 开源"
    ),
    badges = listOf("S", "i"),
    accents = listOf(accentTertiary(), accentPrimary()),
    onClick = { idx -> if (idx == 0) onOpenSettings() else onAbout() }
  )
  Spacer(Modifier.height(16.dp))
}

@Composable
fun AboutDialog(onClose: () -> Unit) {
  val ctx = LocalContext.current
  val version = remember {
    runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?"
  }
  val rust = remember {
    val raw = NativeBridge.version() ?: return@remember "未加载"
    runCatching {
      val o = org.json.JSONObject(raw)
      "${o.optString("version", "?")} · ${o.optString("core", "flux-core")}"
    }.getOrDefault(raw)
  }
  AlertDialog(
    onDismissRequest = onClose,
    confirmButton = { TextButton(onClick = onClose) { Text("知道了") } },
    title = { Text("FluxTunnel", style = MaterialTheme.typography.headlineSmall) },
    text = {
      Column {
        listOf(
          "版本" to version,
          "Rust 核心" to rust,
          "内核" to if (Engine.coreFound) "mihomo 1.19.34 · 随包" else "缺失",
          "隧道" to if (Tunnel.available) "hev-socks5-tunnel · 随包" else "缺失",
          "字体" to "思源黑体 SC / 宋体 SC"
        ).forEach { (k, v) ->
          Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(k, modifier = Modifier.width(88.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(v, modifier = Modifier.weight(1f), maxLines = 2)
          }
        }
        Spacer(Modifier.height(8.dp))
        Text(
          "GPL-3.0 · 字体 SIL OFL 1.1",
          style = MaterialTheme.typography.bodySmall,
          color = MaterialTheme.colorScheme.onSurfaceVariant
        )
      }
    }
  )
}

@Composable
fun RowsCard(
  rows: List<Pair<String, String>>,
  badges: List<String> = emptyList(),
  accents: List<Accent> = emptyList(),
  onClick: (Int) -> Unit = {}
) {
  val cs = MaterialTheme.colorScheme
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(vertical = 6.dp)) {
      rows.forEachIndexed { i, (k, v) ->
        Row(
          Modifier.fillMaxWidth().clickable { onClick(i) }.padding(horizontal = 18.dp, vertical = 14.dp),
          verticalAlignment = Alignment.CenterVertically
        ) {
          accents.getOrNull(i)?.let { acc ->
            Box(
              Modifier.size(36.dp).clip(RoundedCornerShape(12.dp)).background(acc.container),
              contentAlignment = Alignment.Center
            ) {
              Text(badges.getOrElse(i) { "•" }, color = acc.onContainer, fontWeight = FontWeight.Bold)
            }
            Spacer(Modifier.width(14.dp))
          }
          Column(Modifier.weight(1f)) {
            Text(k, style = MaterialTheme.typography.titleSmall)
            if (v.isNotEmpty()) Text(v, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant, maxLines = 1)
          }
          Text("›", color = cs.onSurfaceVariant)
        }
      }
    }
  }
}

