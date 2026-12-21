#!/bin/bash
# 构建 FluxTunnel 原生桌面版（Ubuntu 22.04 amd64）的 .deb 安装包。
# 依赖：cargo（Rust stable）、dpkg-deb；可选的 ImageMagick convert。
# 内核 mihomo 与 Country.mmdb 会按以下顺序查找：
#   1) 环境变量 MIHOMO_BIN / MIHOMO_MMDB
#   2) $HOME/shadow/mihomo、仓库根目录 mihomo、/tmp/Country.mmdb
#   3) 都没有时自动从 GitHub 下载 mihomo v1.19.34 (linux-amd64-compatible)
set -e
cd "$(dirname "$0")"
HERE=$(pwd)
ROOT=$(cd "$HERE/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"

VER=$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')
MIHOMO_VER=v1.19.34
OUT_DIR=${OUT_DIR:-$HERE/dist}

# --- engine binary ---
MIHOMO_BIN=${MIHOMO_BIN:-}
if [ -z "$MIHOMO_BIN" ]; then
  for p in "$HOME/shadow/mihomo" "$ROOT/mihomo" "$HERE/mihomo"; do
    [ -f "$p" ] && MIHOMO_BIN="$p" && break
  done
fi
if [ -z "$MIHOMO_BIN" ]; then
  echo ">> 下载 mihomo ${MIHOMO_VER} (linux-amd64-compatible)"
  curl -fsSL -o /tmp/mihomo.gz "https://github.com/MetaCubeX/mihomo/releases/download/${MIHOMO_VER}/mihomo-linux-amd64-compatible-${MIHOMO_VER}.gz"
  gunzip -f /tmp/mihomo.gz && chmod +x /tmp/mihomo
  MIHOMO_BIN=/tmp/mihomo
fi
echo ">> mihomo: $MIHOMO_BIN"

# --- GeoIP database ---
MMDB=${MIHOMO_MMDB:-}
if [ -z "$MMDB" ]; then
  for p in "$ROOT/crates/flux-app/resources/engine/Country.mmdb" "/tmp/Country.mmdb" "$HERE/Country.mmdb"; do
    [ -f "$p" ] && MMDB="$p" && break
  done
fi
if [ -z "$MMDB" ]; then
  echo ">> 下载 Country.mmdb"
  curl -fsSL -o /tmp/Country.mmdb "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb"
  MMDB=/tmp/Country.mmdb
fi
echo ">> Country.mmdb: $MMDB"

# --- build ---
echo ">> cargo build --release -p flux-desktop"
(cd "$ROOT" && cargo build --release -p flux-desktop)
BIN="$ROOT/target/release/flux-desktop"
[ -x "$BIN" ] || { echo "构建失败：找不到 $BIN"; exit 1; }

STAGE="$HERE/dist/stage"
rm -rf "$HERE/dist" && mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/lib/fluxtunnel" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/icons/hicolor/256x256/apps" \
  "$STAGE/usr/share/doc/flux-tunnel-desktop"
cp "$BIN" "$STAGE/usr/bin/flux-desktop"
strip "$STAGE/usr/bin/flux-desktop" 2>/dev/null || true
cp "$MIHOMO_BIN" "$STAGE/usr/lib/fluxtunnel/mihomo"
chmod 755 "$STAGE/usr/bin/flux-desktop" "$STAGE/usr/lib/fluxtunnel/mihomo"
cp "$MMDB" "$STAGE/usr/lib/fluxtunnel/Country.mmdb"
chmod 644 "$STAGE/usr/lib/fluxtunnel/Country.mmdb"
if [ -f assets/icon-256.png ]; then
  cp assets/icon-256.png "$STAGE/usr/share/icons/hicolor/256x256/apps/flux-tunnel-desktop.png"
elif command -v convert >/dev/null 2>&1; then
  convert assets/icon.png -resize 256x256 "$STAGE/usr/share/icons/hicolor/256x256/apps/flux-tunnel-desktop.png"
else
  cp assets/icon.png "$STAGE/usr/share/icons/hicolor/256x256/apps/flux-tunnel-desktop.png"
fi

cat > "$STAGE/usr/share/applications/flux-tunnel-desktop.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=FluxTunnel
Name[zh_CN]=FluxTunnel
Comment=FluxTunnel native desktop client (Rust + egui, no WebView)
Comment[zh_CN]=FluxTunnel 原生桌面版：mihomo 内核、订阅、测速、连接与规则
Exec=flux-desktop
Icon=flux-tunnel-desktop
Terminal=false
Categories=Network;Utility;
Keywords=proxy;clash;mihomo;tunnel;FluxTunnel;
StartupWMClass=flux-desktop
DESK

cat > "$STAGE/usr/share/doc/flux-tunnel-desktop/README.md" <<'DOC'
# FluxTunnel Linux 原生桌面版 (Ubuntu 22.04 amd64)

纯 Rust 原生桌面软件：Rust + egui/eframe（OpenGL），**不是网页壳**，不含 Electron / Tauri / WebView / WebKit / Python。
内核为随包附带的 mihomo v1.19.34（/usr/lib/fluxtunnel/mihomo）与 Country.mmdb。

## 功能
- 首页：当前出口节点、上传/下载速率曲线与累计流量、运行时长、代理模式（规则/全局/直连）、系统代理开关、自动连接
- 代理节点：搜索、只可用、按延迟排序、真连接测速（可「测速并选最快」）、单击切换节点
- 订阅：添加/更新/删除订阅（Clash / V2Ray / 明文节点），支持「通过本地代理更新订阅」；内置备用节点
- 连接：实时连接列表（主机、规则、链路、上传/下载、时长），可单条关闭或全部关闭
- 规则：显示内核当前实际生效的分流规则
- 日志：应用与 mihomo 内核日志
- 设置：混合端口/控制端口、日志级别、允许局域网、IPv6、真连接测试 URL、连接信息测试网址（默认 https://speed.cloudflare.com/meta）、测速超时、路由预设（绕过大陆/黑名单/全局）、广告拦截、屏蔽 AAAA、浅色/深色主题

## 运行
启动器里打开 FluxTunnel，或终端执行 `flux-desktop`。
数据目录：`~/.config/fluxtunnel-native/`（store.json、nodes.json、runtime/）。
内核路径覆盖：环境变量 `FLUXTUNNEL_ENGINE=/path/to/mihomo`。

## 卸载
`sudo apt remove flux-tunnel-desktop`（或 `sudo dpkg -r flux-tunnel-desktop`）。
DOC

cat > "$STAGE/DEBIAN/control" <<CTL
Package: flux-tunnel-desktop
Version: $VER
Section: net
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.34), libgcc-s1, libssl3, libgl1, libegl1, libx11-6, libxcursor1, libxrandr2, libxi6, libxkbcommon0, libxkbcommon-x11-0, libglib2.0-bin
Maintainer: mcajun87 <mcajun87@users.noreply.github.com>
Installed-Size: $(du -sk "$STAGE/usr" | cut -f1)
Homepage: https://github.com/mcajun87/flux-tunnel-rs
Description: FluxTunnel native desktop client (Rust + egui, no WebView)
 Pure Rust native desktop proxy client for mihomo: subscriptions, real-delay speed
 test, node switching, live connections, rules, logs, system proxy toggle and
 light/dark themes. Bundles mihomo v1.19.34 and Country.mmdb.
CTL

cat > "$STAGE/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
fi
exit 0
POST
chmod 755 "$STAGE/DEBIAN/postinst"

mkdir -p "$OUT_DIR"
DEB="$OUT_DIR/FluxTunnel_${VER}_amd64.deb"
dpkg-deb --build --root-owner-group "$STAGE" "$DEB" >/dev/null
echo ">> 打包完成: $DEB ($(du -h "$DEB" | cut -f1))"
