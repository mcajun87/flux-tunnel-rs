package com.mcajun87.fluxtunnel.compose

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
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
      val scheme = remember(dark, repo.monet) {
        val dynamic = repo.monet && android.os.Build.VERSION.SDK_INT >= 31
        if (dynamic)
          (if (dark) androidx.compose.material3.dynamicDarkColorScheme(ctx)
          else androidx.compose.material3.dynamicLightColorScheme(ctx))
        else if (dark) darkColorScheme() else lightColorScheme()
      }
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
        typography = Typography().let { t ->
          t.copy(
            displaySmall = t.displaySmall.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.5).sp),
            titleLarge = t.titleLarge.copy(fontWeight = FontWeight.SemiBold),
            titleMedium = t.titleMedium.copy(fontWeight = FontWeight.SemiBold)
          )
        }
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
  Scaffold(
    containerColor = MaterialTheme.colorScheme.surface,
    bottomBar = {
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
      if (nodesOpen) {
        NodesScreen { nodesOpen = false }
      } else if (settingsOpen) {
        SettingsScreen(repo) { settingsOpen = false }
      } else when (tab) {
        0 -> Dashboard(repo)
        1 -> Profiles()
        else -> Tools(
          repo = repo,
          onOpenNodes = { nodesOpen = true },
          onOpenSettings = { settingsOpen = true }
        )
      }
    }
  }
}

@Composable
fun Dashboard(repo: SettingsRepo) {
  val cs = MaterialTheme.colorScheme
  val ctx = LocalContext.current
  val scope = rememberCoroutineScope()
  var hint by remember { mutableStateOf<String?>(null) }
  LaunchedEffect(Unit) { Engine.refresh(ctx) }

  fun toggle() {
    if (Engine.running) {
      Engine.stop()
      hint = null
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
    Engine.port = repo.localPort.toIntOrNull()?.coerceIn(1024, 65535) ?: 10808
    hint = "启动中…"
    scope.launch {
      withContext(Dispatchers.IO) {
        Engine.start(ctx, node) { ok, msg ->
          hint = if (ok) {
            val probe = Engine.socksProbe(Engine.port)
            "$msg · 代理握手" + if (probe) "通过" else "失败"
          } else msg
        }
      }
    }
  }

  Spacer(Modifier.height(8.dp))
  Text("仪表盘", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      StatusPill(
        when {
          Engine.busy -> "启动中"
          Engine.running -> "已运行"
          else -> "未运行"
        },
        Engine.running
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
            hint ?: when {
              AppState.selected == null -> "点开「节点」挑一个开始"
              Engine.running -> "内核运行中 · ${AppState.selected!!.server}:${AppState.selected!!.port}"
              else -> "${AppState.selected!!.protocol} · ${AppState.selected!!.server}:${AppState.selected!!.port}"
            },
            style = MaterialTheme.typography.bodySmall,
            color = cs.onSurfaceVariant,
            maxLines = 2
          )
        }
        CirclePlay(Engine.running, ::toggle)
      }
    }
  }
  Spacer(Modifier.height(12.dp))
  Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
    SpeedCard("上传", "0 B/s", "0 B", Modifier.weight(1f))
    SpeedCard("下载", "0 B/s", "0 B", Modifier.weight(1f))
  }
  Spacer(Modifier.height(12.dp))
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      Text("出站模式", style = MaterialTheme.typography.titleMedium)
      Spacer(Modifier.height(12.dp))
      Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("规则", "全局", "直连").forEachIndexed { i, label ->
          val selected = i == 0
          Box(
            Modifier.weight(1f).height(46.dp).clip(InnerShape)
              .background(if (selected) cs.secondaryContainer else cs.surfaceContainerHigh)
              .clickable { },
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
          Text("内置订阅", style = MaterialTheme.typography.titleMedium)
          Text(
            "${NodeStore.load(ctx).size} 个节点 · 随包下发 · 内核" + if (Engine.coreFound) "已随包" else "缺失",
            style = MaterialTheme.typography.bodySmall,
            color = cs.onSurfaceVariant
          )
        }
        Text("更新", color = cs.primary, fontWeight = FontWeight.Medium, modifier = Modifier.clickable { })
      }
    }
  }
  Spacer(Modifier.height(16.dp))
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
fun SpeedCard(title: String, rate: String, total: String, modifier: Modifier = Modifier) {
  val cs = MaterialTheme.colorScheme
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = modifier) {
    Column(Modifier.padding(16.dp)) {
      Text(title, style = MaterialTheme.typography.labelLarge, color = cs.onSurfaceVariant)
      Spacer(Modifier.height(10.dp))
      Text(rate, style = MaterialTheme.typography.titleLarge)
      Spacer(Modifier.height(2.dp))
      Text("累计 $total", style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant)
    }
  }
}

@Composable
fun Profiles() {
  val cs = MaterialTheme.colorScheme
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val count = remember(ctx) { NodeStore.load(ctx).size }
  Spacer(Modifier.height(8.dp))
  Text("配置", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(18.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(cs.primary.copy(alpha = 0.15f)), contentAlignment = Alignment.Center) {
          Text("内", color = cs.primary)
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
          Text("内置订阅", style = MaterialTheme.typography.titleMedium)
          Text("内置 · 随包下发 · $count 节点", style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant)
        }
        Text("更新", color = cs.primary, fontWeight = FontWeight.Medium)
      }
    }
  }
  Spacer(Modifier.height(12.dp))
  Box(
    Modifier.fillMaxWidth().clip(InnerShape).background(cs.surfaceContainerHigh).clickable { }.padding(16.dp),
    contentAlignment = Alignment.Center
  ) { Text("＋ 添加配置", color = cs.primary, fontWeight = FontWeight.Medium) }
}

@Composable
fun Tools(repo: SettingsRepo, onOpenNodes: () -> Unit = {}, onOpenSettings: () -> Unit = {}) {
  val cs = MaterialTheme.colorScheme
  val ctx = androidx.compose.ui.platform.LocalContext.current
  val count = remember { NodeStore.load(ctx).size }
  Spacer(Modifier.height(8.dp))
  Text("工具", style = MaterialTheme.typography.headlineMedium)
  Spacer(Modifier.height(12.dp))
  RowsCard(listOf("节点" to "$count", "请求" to "", "资源" to ""), onClick = { idx -> if (idx == 0) onOpenNodes() })
  Spacer(Modifier.height(12.dp))
  Text("设置", style = MaterialTheme.typography.labelLarge, color = cs.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
  RowsCard(listOf(
    "语言" to "auto",
    "主题" to repo.themeMode,
    "莫奈取色" to if (repo.monet) "已开启" else "关闭",
    "分应用" to "",
    "备份与还原" to "", "进阶配置" to "", "常规" to ""
  ), onClick = { idx -> if (idx == 1 || idx == 2 || idx == 6) onOpenSettings() })
  Spacer(Modifier.height(12.dp))
  Text("其他", style = MaterialTheme.typography.labelLarge, color = cs.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
  RowsCard(listOf("免责声明" to "", "关于" to "0.1.13"))
  Spacer(Modifier.height(16.dp))
}

@Composable
fun RowsCard(rows: List<Pair<String, String>>, onClick: (Int) -> Unit = {}) {
  val cs = MaterialTheme.colorScheme
  Card(shape = CardShape, colors = CardDefaults.cardColors(containerColor = cs.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(vertical = 6.dp)) {
      rows.forEachIndexed { i, (k, v) ->
        Row(
          Modifier.fillMaxWidth().clickable { onClick(i) }.padding(horizontal = 18.dp, vertical = 16.dp),
          verticalAlignment = Alignment.CenterVertically
        ) {
          Text(k, modifier = Modifier.weight(1f))
          if (v.isNotEmpty()) Text(v, color = cs.onSurfaceVariant)
          Spacer(Modifier.width(6.dp))
          Text("›", color = cs.onSurfaceVariant)
        }
      }
    }
  }
}
