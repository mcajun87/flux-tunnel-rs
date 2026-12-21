# flux-desktop — FluxTunnel 原生桌面版（Windows + Linux）

纯 Rust 原生桌面客户端：**Rust + egui/eframe（OpenGL / glow）**，单个可执行文件，不是网页壳——没有 Electron、没有 Tauri、没有 WebView / WebKit、没有 Python，界面与系统集成全部用 Rust 实现。

## 目录结构

| 文件 | 作用 |
| --- | --- |
| `src/main.rs` | 入口：注入思源黑体（Regular/Bold）、窗口图标、启动 `FluxApp` |
| `src/app.rs` | 全部页面：首页 / 代理节点 / 订阅 / 连接 / 规则 / 日志 / 设置 |
| `src/theme.rs` | 浅色 / 深色两套配色（与旧桌面版一致：#1e6fe8 主色） |
| `src/engine.rs` | 生成 mihomo 配置（`flux-core`）并启动内置 `mihomo` 内核、收集日志、轮询控制接口就绪 |
| `src/net.rs` | 本地控制接口（HTTP/1.1 over TcpStream）、订阅下载（镜像回退）、真连接测速、出口检测 |
| `src/sysproxy.rs` | 系统代理：Windows 注册表 `Internet Settings`（带备份还原）；Linux `gsettings org.gnome.system.proxy` |
| `src/state.rs` | 数据目录 `~/.config/fluxtunnel-native`（Windows 为 `%APPDATA%\fluxtunnel-native`）、配置文件、内核查找 |
| `assets/` | `icon.png` / `icon-256.png`（方案 B 图标）、思源黑体、内置备用节点 `sub-mini.txt` |

## 功能

- **首页**：当前出口（节点名、协议、延迟、出口 IP）、上传/下载速率折线图、累计流量、内核版本与运行时长；启动/断开、测速并选最快、出口检测；代理模式（规则/全局/直连）；系统代理开关；自动连接。
- **代理节点**：支持上万节点的虚拟滚动列表；搜索（名称 / 服务器 / 协议 / 国家）、只看可用、按延迟排序；真连接测速（8 并发，超时/可用计数）；单击切换节点（`PUT /proxies/PROXY`）。
- **订阅**：多订阅添加 / 更新 / 删除；更新失败自动回退镜像（ghproxy.net、ghfast.top、gh-proxy.com、ghproxy.cc、raw.gitmirror.com、raw.githack.com、cdn.jsdelivr.net）；可选「通过本地代理更新订阅」；内置备用节点。订阅读取上限 64 MB（大订阅如 1.1 万行 / 1.4 万节点可正常下载）。
- **连接**：实时连接表（主机、规则、链路、上传/下载、时长），单击主机关闭该连接，「全部关闭」清空。
- **规则**：读取内核当前生效的分流规则（类型 / 内容 / 出站）。
- **日志**：应用日志 + mihomo 标准输出，可清空。
- **设置**：混合端口 / 控制端口、日志级别、允许局域网、IPv6、真连接测试 URL（默认 `https://www.gstatic.com/generate_204`）、连接信息测试网址（默认 `https://speed.cloudflare.com/meta`，与 Android 0.1.20 一致）、测速超时、路由预设（绕过大陆 / 黑名单 / 全局）、广告拦截、屏蔽 AAAA、浅色 / 深色主题、打开数据目录。
- **TLS**：订阅/出口检测使用系统 TLS 栈（Linux OpenSSL、Windows SChannel，`native-tls`），遵循系统证书库，能通过公司/校园网出口网关。

## 构建

### Ubuntu 22.04（amd64）打包 .deb

```bash
cd crates/flux-desktop
./build_deb.sh            # 产物: dist/FluxTunnel_<version>_amd64.deb
```

`build_deb.sh` 会自动查找 mihomo（`$MIHOMO_BIN` → `~/shadow/mihomo` → 自动下载 v1.19.34）与 `Country.mmdb`（`$MIHOMO_MMDB` → 仓库内 → 自动下载），
安装到 `/usr/bin/flux-desktop`、`/usr/lib/fluxtunnel/{mihomo,Country.mmdb}`、`/usr/share/applications/flux-tunnel-desktop.desktop`、`/usr/share/icons/hicolor/256x256/apps/flux-tunnel-desktop.png`。

依赖：Rust stable、`dpkg-deb`；运行依赖：`libc6 libgcc-s1 libssl3 libgl1 libegl1 libx11-6 libxcursor1 libxrandr2 libxi6 libxkbcommon0 libxkbcommon-x11-0 libglib2.0-bin`。

### Windows（x64）

GitHub Actions `windows.yml` 在 `windows-latest` 上执行 `cargo build --release -p flux-desktop`，并下载 `mihomo-windows-amd64-compatible-v1.19.34` 与 `Country.mmdb`，
打包成 `FluxTunnel_<version>_windows_x64.zip`（内含 `FluxTunnel.exe`、`mihomo.exe`、`Country.mmdb`、`README.txt`）。解压后直接运行 `FluxTunnel.exe`。

本地编译：`cargo build --release -p flux-desktop`（产物 `target/release/flux-desktop.exe`，把 `mihomo.exe`、`Country.mmdb` 放到 exe 同目录即可）。

## 内核与数据

- 内核查找顺序：环境变量 `FLUXTUNNEL_ENGINE` → exe 同目录 / `engine` / `resources/engine` / `../resources/engine` → 配置目录 `engine` →（Linux）`/usr/lib/fluxtunnel`、`/opt/fluxtunnel` → `PATH` 中的 `mihomo` / `clash-meta` / `clash`。
- 数据目录：Linux `~/.config/fluxtunnel-native/`，Windows `%APPDATA%\fluxtunnel-native\`；`store.json`（设置/订阅/选中节点）、`nodes.json`（节点缓存）、`runtime/`（`config.yaml`、`Country.mmdb`、`rulesets/`、`cache.db`）。
- 退出时若系统代理是 FluxTunnel 打开的，会先还原再退出；内核子进程随主进程结束。
