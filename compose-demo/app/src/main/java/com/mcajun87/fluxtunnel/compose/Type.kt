package com.mcajun87.fluxtunnel.compose

import androidx.compose.material3.Typography
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/**
 * 字体：思源黑体（Noto Sans SC）+ 思源宋体（Noto Serif SC），两者均为开源字体。
 * 已按 GB2312 + 常用符号做子集，随包下发，避免依赖系统字体（各家 ROM 的中文字形差异很大）。
 */
val HanSans = FontFamily(
  Font(R.font.source_han_sans_regular, FontWeight.Normal),
  Font(R.font.source_han_sans_bold, FontWeight.Bold)
)

val HanSerif = FontFamily(
  Font(R.font.source_han_serif_regular, FontWeight.Normal),
  Font(R.font.source_han_serif_bold, FontWeight.Bold)
)

/** M3 Expressive 排版：标题用宋体压住气质，正文/标签用黑体保证小字号清晰 */
fun fluxTypography(): Typography {
  val t = Typography()
  return t.copy(
    displayLarge = t.displayLarge.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold, letterSpacing = (-1).sp),
    displayMedium = t.displayMedium.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold, letterSpacing = (-0.75).sp),
    displaySmall = t.displaySmall.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold, letterSpacing = (-0.5).sp),
    headlineLarge = t.headlineLarge.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold, letterSpacing = (-0.25).sp),
    headlineMedium = t.headlineMedium.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold, letterSpacing = (-0.25).sp),
    headlineSmall = t.headlineSmall.copy(fontFamily = HanSerif, fontWeight = FontWeight.Bold),
    titleLarge = t.titleLarge.copy(fontFamily = HanSans, fontWeight = FontWeight.Bold),
    titleMedium = t.titleMedium.copy(fontFamily = HanSans, fontWeight = FontWeight.Bold),
    titleSmall = t.titleSmall.copy(fontFamily = HanSans, fontWeight = FontWeight.Normal),
    bodyLarge = t.bodyLarge.copy(fontFamily = HanSans),
    bodyMedium = t.bodyMedium.copy(fontFamily = HanSans),
    bodySmall = t.bodySmall.copy(fontFamily = HanSans),
    labelLarge = t.labelLarge.copy(fontFamily = HanSans),
    labelMedium = t.labelMedium.copy(fontFamily = HanSans),
    labelSmall = t.labelSmall.copy(fontFamily = HanSans)
  )
}
