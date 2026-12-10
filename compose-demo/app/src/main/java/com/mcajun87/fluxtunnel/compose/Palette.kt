package com.mcajun87.fluxtunnel.compose

import android.content.Context
import android.os.Build
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/**
 * Expressive 配色：不靠单一品牌色铺满整个 App，而是按“功能分区”分配主/次/第三色。
 * - 主色（紫）：连接状态、开关、仪表盘主卡
 * - 次色（青）：节点、测速、流量
 * - 第三色（品红）：设置、配置、关于
 * 开启动态取色时，三个槽位全部来自壁纸（Android 12+ / 17 的 Monet），
 * 所以不同壁纸、不同机型下同一个 App 的每一块功能区域颜色都不一样。
 */
private val BrandLight = lightColorScheme(
  primary = Color(0xFF5B45E0),
  onPrimary = Color(0xFFFFFFFF),
  primaryContainer = Color(0xFFE6E0FF),
  onPrimaryContainer = Color(0xFF1A0068),
  secondary = Color(0xFF00696E),
  onSecondary = Color(0xFFFFFFFF),
  secondaryContainer = Color(0xFFA8F0F4),
  onSecondaryContainer = Color(0xFF00201F),
  tertiary = Color(0xFF9A2C6B),
  onTertiary = Color(0xFFFFFFFF),
  tertiaryContainer = Color(0xFFFFD9E6),
  onTertiaryContainer = Color(0xFF3B0025),
  error = Color(0xFFBA1A1A),
  onError = Color(0xFFFFFFFF),
  background = Color(0xFFFBFAFF),
  onBackground = Color(0xFF1B1B21),
  surface = Color(0xFFFBFAFF),
  onSurface = Color(0xFF1B1B21),
  surfaceVariant = Color(0xFFE4E1EC),
  onSurfaceVariant = Color(0xFF46464F),
  outline = Color(0xFF777680)
).copy(
  surfaceContainerLowest = Color(0xFFFFFFFF),
  surfaceContainerLow = Color(0xFFF5F2FB),
  surfaceContainer = Color(0xFFEFECF6),
  surfaceContainerHigh = Color(0xFFE9E6F1),
  surfaceContainerHighest = Color(0xFFE3E0EB),
  surfaceTint = Color(0xFF5B45E0)
)

private val BrandDark = darkColorScheme(
  primary = Color(0xFFC9C0FF),
  onPrimary = Color(0xFF25128A),
  primaryContainer = Color(0xFF4234C9),
  onPrimaryContainer = Color(0xFFE6E0FF),
  secondary = Color(0xFF4FD8DE),
  onSecondary = Color(0xFF00363A),
  secondaryContainer = Color(0xFF004F54),
  onSecondaryContainer = Color(0xFFA8F0F4),
  tertiary = Color(0xFFFFB0D2),
  onTertiary = Color(0xFF571138),
  tertiaryContainer = Color(0xFF7A1B52),
  onTertiaryContainer = Color(0xFFFFD9E6),
  error = Color(0xFFFFB4AB),
  onError = Color(0xFF690005),
  background = Color(0xFF0D0D13),
  onBackground = Color(0xFFE6E1E9),
  surface = Color(0xFF0F0F16),
  onSurface = Color(0xFFE6E1E9),
  surfaceVariant = Color(0xFF47464F),
  onSurfaceVariant = Color(0xFFC8C5D0),
  outline = Color(0xFF928F9A)
).copy(
  surfaceContainerLowest = Color(0xFF09090E),
  surfaceContainerLow = Color(0xFF14141B),
  surfaceContainer = Color(0xFF1A1A22),
  surfaceContainerHigh = Color(0xFF24242C),
  surfaceContainerHighest = Color(0xFF2E2E37),
  surfaceTint = Color(0xFFC9C0FF)
)

fun fluxScheme(ctx: Context, dark: Boolean, monet: Boolean): ColorScheme {
  if (monet && Build.VERSION.SDK_INT >= 31) {
    return if (dark) dynamicDarkColorScheme(ctx) else dynamicLightColorScheme(ctx)
  }
  return if (dark) BrandDark else BrandLight
}

/** 一个功能分区用到的三种色槽 */
@Immutable
data class Accent(val main: Color, val container: Color, val onContainer: Color)

@Composable
fun accentPrimary(): Accent {
  val cs = MaterialTheme.colorScheme
  return Accent(cs.primary, cs.primaryContainer, cs.onPrimaryContainer)
}

@Composable
fun accentSecondary(): Accent {
  val cs = MaterialTheme.colorScheme
  return Accent(cs.secondary, cs.secondaryContainer, cs.onSecondaryContainer)
}

@Composable
fun accentTertiary(): Accent {
  val cs = MaterialTheme.colorScheme
  return Accent(cs.tertiary, cs.tertiaryContainer, cs.onTertiaryContainer)
}
