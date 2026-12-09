package com.mcajun87.fluxtunnel

import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import org.json.JSONObject

/**
 * FluxTunnel 原生桥：
 *  - FluxMonet.accents()  读系统莫奈取色（Android 12+）
 *  - FluxMonet.setBars(d) 同步状态栏/导航栏图标明暗
 * 由 CI 在 tauri android init 之后覆盖 gen/android 下的模板文件，保证每轮构建生效。
 */
class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    window.decorView.post {
      webView = findWebView(window.decorView)
      webView?.addJavascriptInterface(Bridge(), "FluxMonet")
    }
  }

  private fun findWebView(v: View): WebView? {
    if (v is WebView) return v
    if (v is ViewGroup) {
      for (i in 0 until v.childCount) {
        val found = findWebView(v.getChildAt(i))
        if (found != null) return found
      }
    }
    return null
  }

  private fun colorHex(resId: Int): String? {
    return try {
      val c = resources.getColor(resId, theme)
      String.format("#%06X", 0xFFFFFF and c)
    } catch (e: Throwable) {
      null
    }
  }

  private fun sysColor(name: String): String? {
    val id = resources.getIdentifier(name, "color", "android")
    return if (id == 0) null else colorHex(id)
  }

  inner class Bridge {
    @JavascriptInterface
    fun accents(): String {
      val json = JSONObject()
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        sysColor("system_accent1_200")?.let { json.put("primaryDark", it) }
        sysColor("system_accent1_500")?.let { json.put("primaryLight", it) }
        sysColor("system_accent1_800")?.let { json.put("containerLight", it) }
      }
      json.put("api", Build.VERSION.SDK_INT)
      return json.toString()
    }

    @JavascriptInterface
    fun setBars(dark: Boolean) {
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
      runOnUiThread {
        val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
          WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        val ctrl = window.insetsController
        if (dark) ctrl?.setSystemBarsAppearance(0, mask)
        else ctrl?.setSystemBarsAppearance(mask, mask)
      }
    }
  }
}
