package com.mcajun87.fluxtunnel.compose

import android.util.Log
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/**
 * mihomo 的外部控制器（127.0.0.1:9090）：
 * 出站模式切换、节点真实可用性测试（走代理的 URL 测试，比 TCP ping 准）。
 */
object Controller {
  private const val BASE = "http://127.0.0.1:9090"

  /** mode: rule / global / direct */
  fun patchMode(mode: String): Boolean {
    val code = runCatching {
      val c = URL("$BASE/configs").openConnection() as HttpURLConnection
      c.requestMethod = "PATCH"
      c.doOutput = true
      c.connectTimeout = 1500
      c.readTimeout = 2500
      c.setRequestProperty("Content-Type", "application/json")
      c.outputStream.use { it.write("{\"mode\":\"$mode\"}".toByteArray()) }
      val r = c.responseCode
      runCatching { c.inputStream.close() }
      c.disconnect()
      r
    }.getOrDefault(-1)
    val ok = code in 200..299
    if (!ok) Log.w("FluxCtl", "patch mode $mode 失败($code)")
    return ok
  }

  /** 在 PROXY 组里切换节点（内核不重启） */
  fun select(name: String, group: String = "PROXY"): Boolean {
    val enc = URLEncoder.encode(group, "UTF-8")
    val code = runCatching {
      val c = URL("$BASE/proxies/$enc").openConnection() as HttpURLConnection
      c.requestMethod = "PUT"
      c.doOutput = true
      c.connectTimeout = 1500
      c.readTimeout = 2500
      c.setRequestProperty("Content-Type", "application/json")
      val body = JSONObject().put("name", name).toString()
      c.outputStream.use { it.write(body.toByteArray()) }
      val r = c.responseCode
      runCatching { c.inputStream.close() }
      c.disconnect()
      r
    }.getOrDefault(-1)
    val ok = code in 200..299
    if (!ok) Log.w("FluxCtl", "select $name 失败($code)")
    return ok
  }

  /** GET 任意控制器接口，失败返回 null（内核未运行时很常见） */
  fun getJson(path: String, timeoutMs: Int = 3000): JSONObject? = runCatching {
    val c = URL("$BASE$path").openConnection() as HttpURLConnection
    c.connectTimeout = 1500
    c.readTimeout = timeoutMs
    val code = c.responseCode
    if (code !in 200..299) {
      runCatching { c.errorStream?.close() }
      c.disconnect()
      return@runCatching null
    }
    val body = c.inputStream.bufferedReader().use { it.readText() }
    c.disconnect()
    JSONObject(body)
  }.getOrNull()

  /** 返回真实代理往返延迟（毫秒），失败 -1 */
  fun delay(
    name: String,
    url: String = "https://www.gstatic.com/generate_204",
    timeoutMs: Int = 5000
  ): Long = runCatching {
    val enc = URLEncoder.encode(name, "UTF-8")
    val q = URLEncoder.encode(url, "UTF-8")
    val c = URL("$BASE/proxies/$enc/delay?url=$q&timeout=$timeoutMs").openConnection() as HttpURLConnection
    c.connectTimeout = 2000
    c.readTimeout = timeoutMs + 3000
    val code = c.responseCode
    if (code !in 200..299) {
      runCatching { c.errorStream?.close() }
      c.disconnect()
      return@runCatching -1L
    }
    val body = c.inputStream.bufferedReader().use { it.readText() }
    c.disconnect()
    JSONObject(body).optLong("delay", -1L)
  }.getOrDefault(-1L)
}
