# FluxTunnel

![FluxTunnel 原生桌面版首页](docs/desktop-native/home-light.png)

> Rust 重写的代理客户端：**原生桌面版（Windows x64 / Ubuntu 22.04 amd64，Rust + egui/eframe，纯原生软件，不是网页壳）** + Android 版，主内核 [mihomo](https://github.com/MetaCubeX/mihomo)。

**桌面端（`crates/flux-desktop`）**：纯 Rust + egui/eframe（OpenGL）原生 GUI，不含 Electron / Tauri / WebView / WebKit / Python。界面、系统代理（Windows 注册表 `Internet Settings` / GNOME `gsettings`）、订阅下载与镜像回退、真连接测速、节点切换、连接/规则查看、日志全部原生实现，详见 [crates/flux-desktop/README.md](crates/flux-desktop/README.md)。

- Windows：`FluxTunnel_<version>_windows_x64.zip`（`FluxTunnel.exe` + `mihomo.exe` v1.19.34 + `Country.mmdb`，解压即用，`windows.yml` 在 windows-latest 上构建）
- Ubuntu 22.04：`FluxTunnel_<version>_amd64.deb`（`crates/flux-desktop/build_deb.sh` 打包，内核位于 `/usr/lib/fluxtunnel/mihomo`）
- 页面：首页 / 代理节点 / 订阅 / 连接 / 规则 / 日志 / 设置，浅色与深色主题

> 历史说明：`crates/flux-app`（Tauri 2 + `ui/` 静态 HTML/JS 网页壳旧桌面版）已被 `crates/flux-desktop` 取代，下方旧功能列表仅对应旧版；新桌面版功能以 `crates/flux-desktop/README.md` 为准。

默认订阅（可在「订阅」页修改）：

```
https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

该订阅约 **47,000 行 / 18 MB**，解析去重后约 **21,000 个唯一节点**，覆盖 VLESS / VMess / Trojan / Shadowsocks / Hysteria2 / TUIC / WireGuard 与 SOCKS5。

---

## 功能

### 订阅与节点
- Base64、明文节点列表自动识别；支持 `ss`、`vmess`、`vless`、`trojan`、`hysteria2` / `hy2`、`tuic`、`wireguard`、`socks5`。SSR 与 HTTP 节点照常解析入库，但标记「不支持」并排除在引擎配置外。
- 多订阅管理、按订阅配置自动更新间隔、节点去重、收藏、按协议 / 状态 / 国家 / 延迟筛选。
- 内置镜像回退：直连失败时依次尝试 `ghproxy`、`ghfast`、`gh-proxy`、`gitmirror`、`jsDelivr`、`githack`，最后回退到 GitHub API。
- 本地订阅文件导入（`txt` / `yaml` / `yml`），适合离线或自建节点。
- 21k 节点虚拟滚动列表，搜索、排序、批量测速不卡顿。

### 连接与测速
- 通过 mihomo 控制器 API 切节点、测真实延迟、切规则 / 全局 / 直连模式。
- 两种测速：延迟测速（默认 gstatic 的 generate_204）与下载测速（10 MB 文件），并发数与超时可配；支持「测速并选最快」。
- 一键恢复上次节点；启动时可选自动连接。
- **代理网络（IE 代理）开关**：开 = 写入系统代理，关 = 直接写回启用前的原始 `ProxyServer` / `ProxyOverride` 并清掉 PAC，避免残留设置把浏览器劫持到死端口；设置页有诊断面板可看 `enable / server / listening / dead / PAC` 全量状态。
- TUN 模式（需管理员），FakeIP 只对 TUN 生效。
- 流量统计、实时日志、托盘常驻、开机自启。

### 规则与分流
- 三套内置预置：绕过大陆（Whitelist）、黑名单（Blacklist）、全局（Global），另有全局模式直接 `MATCH` 兜底。
- 自定义规则改为**结构化规则表**：类型（`DOMAIN-SUFFIX` / `DOMAIN` / `DOMAIN-KEYWORD` / `IP-CIDR` / `IP-CIDR6` / `GEOIP` / `PROCESS-NAME` / 整行 `RAW`）、内容、出站（代理 / 直连 / 拒绝）、备注、启用开关、上下移与删除；保存时逐行校验，含逗号或 IP 缺掩码的行直接跳过。
- 规则集即 mihomo `rule-providers`：可手工添加或一键导入（粘贴 JSON 数组 / 选 `.json`），字段含别名、行为（`domain` / `ipcidr` / `classical`）、出站、更新间隔、启用开关；落库后生成 `rs_<key>` provider 与对应 `RULE-SET` 规则。
- 域名解析策略三档，照 v2rayN 写进内核的 Xray `routing.domainStrategy` 语义实现：`AsIs` 不解析、IP 规则一律带 `no-resolve`；`IPOnDemand` 保持导入顺序、遇 IP 规则即解析；`IPIfNonMatch` 域名规则全不命中才解析，因此生成配置时会把 IP 类规则与 `ipcidr` 规则集整体挪到域名类规则集之后（`classical` 集合无法窥探内部，保持原位）。
- 广告拦截单一开关：挂 `Loyalsoldier/clash-rules` 的 `reject.txt`（`domain` 行为）规则集，`RULE-SET,...,REJECT`，随上游每天更新。

### 界面
- 深色 / 浅色主题（白色 / 黑色分段开关）+ 6 色主题色板，按钮、开关、图表线条跟着变。
- 必应每日一图做成全局壁纸，卡片浮在图上；侧栏底部缩略图可换图。
- 八个页面：首页概览、代理节点、订阅、连接、规则、日志、测试、设置；「测试」页是 13 项流媒体 / AI 解锁检测（Bilibili 两区、ChatGPT、Claude、Gemini、Muse AI、YouTube Premium、Bahamut、Netflix、Disney+、Prime Video、Spotify、TikTok）。
- 无前端构建步骤：`ui/` 是纯静态 HTML/CSS/JS，Tauri 直接加载，CI 不需要 Node。

## 架构

```
crates/flux-core     纯 Rust：订阅解码、URI 解析、节点模型、mihomo / Xray 配置生成、规则分层
crates/flux-app      Tauri 2 应用：状态持久化、订阅下载、内核进程管理、系统代理、托盘、更新检查
ui/                  静态前端（无 npm）
resources/engine/    mihomo.exe + xray.exe + Country.mmdb（CI 下载，不入库）
```

代理协议实现交给 **mihomo**（Clash.Meta 内核）与 **Xray**，FluxTunnel 只负责 UI、订阅、配置生成、进程与系统集成。默认按协议自动选内核（mihomo 优先，Xray 兜底），也可在设置里对单个协议强制指定内核。

## 构建

### 前置
- Rust stable（Windows 推荐 MSVC 工具链）
- Tauri 2 系统依赖（Windows 只需 WebView2，Win10/11 自带）
- 把内核放进 `crates/flux-app/resources/engine/`：
  - `mihomo.exe`（[MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo) releases）
  - `xray.exe`（[XTLS/Xray-core](https://github.com/XTLS/Xray-core) releases，可选）
  - `Country.mmdb`（[Loyalsoldier/geoip](https://github.com/Loyalsoldier/geoip) releases）
  - 也可在设置里填 `engine_path` 指向别处的内核。

```powershell
# Windows 本地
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

CI 拆成两个独立工作流：`.github/workflows/windows.yml` 下载 mihomo v1.19.x、Country.mmdb 与 Xray v26.11.9，跑 `cargo test -p flux-core`，出 NSIS 安装包并发布到 Release；`.github/workflows/android.yml` 拉 FlClash 官方 APK，重打包改名为 FluxTunnel 并签名，与 Windows 同版本同 Release 发布。版本号与发布说明分别取自 `Cargo.toml` 和 `docs/RELEASE_NOTES.md`。Android 说明见 [`docs/ANDROID.md`](docs/ANDROID.md)。

## 开发辅助

```powershell
# 解析本地订阅并生成引擎配置，打印协议统计
cargo run -p flux-core --example parse_sub -- path/to/decoded.txt
```

本地调试环境变量：

| 变量 | 作用 |
| --- | --- |
| `FLUX_ENGINE_PATH` | 指定 mihomo 可执行文件 |
| `FLUX_SEED_FILE` | 首次启动时导入本地订阅文件，跳过网络拉取 |
| `FLUX_NO_ENGINE=1` | 不自动启动内核（只调 UI 时使用） |

## 数据目录

`%APPDATA%\com.mcajun87.fluxtunnel\`（Windows）：

- `store.json`：设置、订阅、收藏、规则表与规则集
- `nodes.json`：解析后的节点缓存
- `runtime/config.yaml`：生成的 mihomo 配置
- `runtime/rulesets/`：内核下载的规则集缓存
- `engine.log`：内核日志（「日志」页同时展示）
- `bing/`：必应每日一图缓存
- `proxy_backup.txt`：系统代理原始值存档

## 已知限制

- **SSR / HTTP 节点不支持**：解析后标记「不支持」，不会写进内核配置。当前订阅里这类节点占比很小。
- **首次加载 21k 节点约需 30–60 秒**：mihomo 要为每个节点建 outbound。设置里可限制交给内核的节点数（`max_engine_nodes`）以加快启动。
- 系统代理的自动切换只在 Windows 实现；macOS / Linux 会提示手动设置。
- TUN 需要管理员权限；FakeIP 仅 TUN 生效。
- Xray 侧车没有 uTLS 指纹伪装，依赖该特性的节点会连不上。
- 免费节点本身可用率低（抽样约 5–25%），建议先测速再选。

## 许可证

GPL-3.0-or-later。mihomo 与 Xray 各自以其许可证作为独立进程分发。
