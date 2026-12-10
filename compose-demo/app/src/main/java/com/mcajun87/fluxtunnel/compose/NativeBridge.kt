package com.mcajun87.fluxtunnel.compose

import org.json.JSONObject

/**
 * 与 Rust 核心的 JNI 桥。库没打进包或加载失败时 [loaded] 为 false，
 * 上层回退到纯 Kotlin 解析（只用于兜底，功能会缩水）。
 */
object NativeBridge {
  val loaded: Boolean = runCatching { System.loadLibrary("flux_jni") }.isSuccess

  external fun version(): String
  external fun parseNodes(body: String): String
  external fun engineCount(body: String): String
  external fun tcpPing(host: String, port: Int, timeoutMs: Int): Int
  external fun buildEngineYaml(body: String, index: Int, mixedPort: Int): String
  external fun buildEngineAll(body: String, mixedPort: Int, selected: Int, dns: String): String

  /** 全量节点配置：yaml + (订阅下标 → clash 内节点名) 映射 */
  class EngineConfig(val yaml: String, val names: Map<Int, String>)

  fun engineAll(body: String, mixedPort: Int, selected: Int, dns: String = ""): EngineConfig? {
    if (!loaded) return null
    val raw = runCatching { buildEngineAll(body, mixedPort, selected, dns) }.getOrNull() ?: return null
    val root = runCatching { JSONObject(raw) }.getOrNull() ?: return null
    if (!root.optBoolean("ok")) return null
    val yaml = root.optString("yaml", "").ifEmpty { return null }
    val arr = root.optJSONArray("nodes") ?: return EngineConfig(yaml, emptyMap())
    val map = HashMap<Int, String>()
    for (i in 0 until arr.length()) {
      val o = arr.optJSONObject(i) ?: continue
      map[o.optInt("index", -1)] = o.optString("name", "")
    }
    return EngineConfig(yaml, map)
  }

  /** 生成某个节点可直接被内核加载的配置；失败返回 null。 */
  fun engineYaml(body: String, index: Int, mixedPort: Int): String? {
    if (!loaded) return null
    val raw = runCatching { buildEngineYaml(body, index, mixedPort) }.getOrNull() ?: return null
    val root = runCatching { JSONObject(raw) }.getOrNull() ?: return null
    if (!root.optBoolean("ok")) return null
    return root.optString("yaml", "").ifEmpty { null }
  }

  /** 真实 TCP 握手延迟（ms），不可达返回 -1。 */
  fun ping(host: String, port: Int, timeoutMs: Int = 2500): Int {
    if (!loaded || port <= 0) return -1
    return runCatching { tcpPing(host, port, timeoutMs) }.onFailure {
      android.util.Log.w("FluxJni", "tcpPing $host:$port failed: $it")
    }.getOrDefault(-1)
  }

  fun coreVersion(): String {
    if (!loaded) return "kotlin"
    val raw = runCatching { version() }.getOrNull() ?: return "?"
    return runCatching { JSONObject(raw).optString("version", "?") }.getOrDefault("?")
  }

  /** 交给 Rust 解析订阅正文（明文或整段 base64 都可以）。 */
  fun nodes(body: String): List<NodeItem>? {
    if (!loaded) return null
    val raw = runCatching { parseNodes(body) }.getOrNull() ?: return null
    val root = runCatching { JSONObject(raw) }.getOrNull() ?: return null
    if (!root.optBoolean("ok")) return null
    val arr = root.optJSONArray("nodes") ?: return null
    val out = ArrayList<NodeItem>(arr.length())
    for (i in 0 until arr.length()) {
      val o = arr.optJSONObject(i) ?: continue
      out.add(
        NodeItem(
          name = o.optString("name", "未命名"),
          protocol = o.optString("protocol", "unknown").uppercase(),
          server = o.optString("server", "—"),
          port = o.optInt("port", 0),
          idx = i,
          raw = o.optString("raw", "")
        )
      )
    }
    return out
  }
}

