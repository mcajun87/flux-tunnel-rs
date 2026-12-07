# FluxTunnel

> Rust 重写的桌面代理客户端：**Clash Verge Rev 风格界面 + v2rayN 风格工作流**，内置 Rust 代理内核 [clash-rs](https://github.com/Watfaq/clash-rs)。

FluxTunnel 是一个从零实现的 Tauri 2 + Rust 桌面应用，不再套壳 Clash Verge Rev、也不调用 v2rayN。它直接解析订阅链接里的节点 URI，生成 Clash 兼容配置，并驱动 Rust 编写的 clash-rs 内核完成真实代理连接。

默认订阅（可在「订阅」页修改）：

```
https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

该订阅约 **47,000 行 / 18 MB**，解析去重后约 **21,000 个唯一节点**，覆盖 VLESS / VMess / Trojan / Shadowsocks / Hysteria2 / TUIC / WireGuard 与少量 SSR。

---

## 功能

### 订阅与节点
- Base64、明文节点列表自动识别；支持 `ss`、`ssr`、`vmess`、`vless`、`trojan`、`hysteria2` / `hy2`、`tuic`、`wireguard`、`socks5`、`http`。
- 多订阅管理、自动更新、节点去重、收藏、按协议 / 状态 / 国家 / 延迟筛选。
- 内置镜像回退：直连失败时自动尝试 `ghproxy`、`ghfast`、`gh-proxy`、`gitmirror`、`jsDelivr`、`githack`，最后回退到 GitHub API。
- 本地订阅文件导入（`txt/yaml/yml`），适合离线或自建节点。
- 21k 节点虚拟滚动列表，搜索 / 排序不卡顿。

### 连接与测速
- 通过 clash-rs 控制器 API 切换节点、测真实延迟、开关规则 / 全局 / 直连模式。
- 批量测速（默认并发 16，可取消），自动选择最快节点。
- 一键恢复上次节点；启动时可选自动连接。
- 系统代理（Windows 注册表 + InternetSetOption）与 TUN 模式（需管理员）。
- 流量统计、实时日志、托盘常驻。

### 界面
- 深色 / 浅色主题，Clash Verge Rev 风格侧边栏、卡片、Hero、开关与节点表格。
- 首页概览、节点列表、订阅、规则、设置、日志六个页面。
- 无前端构建步骤：`ui/` 是纯静态 HTML/CSS/JS，Tauri 直接加载，CI 不需要 Node。

## 架构

```
crates/flux-core     纯 Rust：订阅解码、URI 解析、节点模型、Clash 配置生成
crates/flux-app      Tauri 2 应用：状态持久化、订阅下载、引擎进程管理、系统代理、托盘
ui/                  静态前端（无 npm）
resources/engine/    clash-rs 内核（CI 下载，本地用脚本拉取）
```

代理协议实现交给 **clash-rs**（同样是 Rust，GPL-3.0），FluxTunnel 负责 UI、订阅、配置、进程与系统集成。这样既保持 Rust 技术栈，又能真正连上节点，而不是自己写半成品协议栈。

## 构建

### 前置
- Rust stable（Windows 推荐 MSVC 工具链；GNU 工具链也可编译）
- Tauri 2 系统依赖（Windows 只需 WebView2，Win10/11 自带）
- 把 clash-rs 放到 `crates/flux-app/resources/engine/`：
  - Windows：`clash-rs.exe`
  - macOS / Linux：`clash-rs`
  - 或设置环境变量 `FLUX_ENGINE_PATH` 指向内核。

```powershell
# Windows 本地
./scripts/fetch-engine.ps1
cargo test -p flux-core
cargo build -p flux-tunnel
# 运行（开发）
cargo run -p flux-tunnel
```

### 打包

```powershell
cargo install tauri-cli --version "^2"
cd crates/flux-app
cargo tauri build
```

CI（`.github/workflows/build.yml`）会下载 Windows 版 clash-rs 并生成 NSIS 安装包；`.github/workflows/android.yml` 会打包 FlClash 的 arm64 / armv7 APK（Android 端直接使用 FlClash）。

## 开发辅助

```powershell
# 解析本地订阅并生成引擎配置，打印协议统计
cargo run -p flux-core --example parse_sub -- path/to/decoded.txt
```

本地调试环境变量：

| 变量 | 作用 |
| --- | --- |
| `FLUX_ENGINE_PATH` | 指定 clash-rs 可执行文件 |
| `FLUX_SEED_FILE` | 首次启动时导入本地订阅文件，跳过网络拉取 |
| `FLUX_NO_ENGINE=1` | 不自动启动内核（只调 UI 时使用） |

## 数据目录

`%APPDATA%\com.mcajun87.fluxtunnel\`（Windows）：

- `store.json`：设置、订阅、收藏
- `nodes.json`：解析后的节点缓存
- `runtime/config.yaml`：生成的 Clash 配置
- `engine.log`：内核日志（内存日志同时可在「日志」页查看）

## 已知限制

- **SSR 不支持**：clash-rs 不实现 ShadowsocksR，订阅中的 SSR 节点会显示但标记「不支持」。当前订阅中约 31 条。
- **首次加载 21k 节点约需 30–60 秒**：clash-rs 要为每个节点构建 outbound。设置里可限制引擎加载数量（`max_engine_nodes`）以加快启动。
- 系统代理自动切换目前只实现 Windows；macOS/Linux 会提示手动设置。
- TUN 需要管理员权限；Windows 使用 clash-rs 内置 Wintun。
- 大量免费节点本身可用率低（抽样约 5–25%），建议先测速再选择。

## 许可证

GPL-3.0-or-later。clash-rs 亦为 GPL-3.0，作为独立进程分发。
