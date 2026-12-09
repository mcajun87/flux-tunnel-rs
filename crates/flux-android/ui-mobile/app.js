const invoke = window.__TAURI__.core.invoke;

const state = { subs: [], nodes: [], current: null, search: "", sort: "default", page: "dashboard" };

const TITLES = { dashboard: "仪表盘", profiles: "配置", tools: "工具", nodes: "节点", settings: "设置" };

function el(id) {
  return document.getElementById(id);
}

function toast(text) {
  const t = el("toast");
  t.textContent = text;
  t.classList.add("show");
  clearTimeout(t._timer);
  t._timer = setTimeout(() => t.classList.remove("show"), 1800);
}

function flagOf(country, name) {
  let code = (country || "").toUpperCase();
  if (code.length !== 2) {
    const m = (name || "").match(/^\s*([A-Za-z]{2})\s/);
    code = m ? m[1].toUpperCase() : "";
  }
  if (code.length !== 2) return "🌐";
  return String.fromCodePoint(
    0x1f1e6 + code.charCodeAt(0) - 65,
    0x1f1e6 + code.charCodeAt(1) - 65
  );
}

function ago(ts) {
  if (!ts) return "未更新";
  const diff = Date.now() / 1000 - ts;
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  return `${Math.floor(diff / 86400)} 天前`;
}

function goPage(page) {
  state.page = page;
  document.querySelectorAll(".page").forEach((p) => p.classList.remove("active"));
  el(`page-${page}`).classList.add("active");
  el("page-title").textContent = TITLES[page] || "FluxTunnel";
  document.querySelectorAll("nav button").forEach((b) => {
    b.classList.toggle("active", b.dataset.page === page);
  });
  const main = document.querySelector("main");
  if (main) main.scrollTop = 0;
}

function renderDashboard(snap) {
  const total = snap.node_total || 0;
  el("dash-node-meta").textContent = `${total} 节点 · ${snap.subs.length} 订阅`;
  el("tool-node-count").textContent = String(total);
  const node = state.current || state.nodes[0];
  if (!node) return;
  state.current = node;
  el("dash-flag").textContent = flagOf(node.country, node.name);
  el("dash-node").textContent = node.name;
  el("dash-org").textContent = node.subscription_id === "builtin" ? "builtin" : (node.tag || "remote");
}

function renderSubs(snap) {
  const list = el("sub-list");
  list.innerHTML = "";
  el("profiles-empty").style.display = snap.subs.length ? "none" : "flex";
  snap.subs.forEach((s) => {
    const builtin = s.source === "builtin";
    const card = document.createElement("div");
    card.className = "card sub-card";
    const initial = (s.name || "S").trim().slice(0, 1).toUpperCase();
    card.innerHTML = `
      <div class="sub-icon">${initial}</div>
      <div class="sub-body">
        <div class="sub-title-row">
          <div class="sub-title">${s.name}</div>
          <div class="tag">${builtin ? "内置" : "远程"}</div>
        </div>
        <div class="sub-url">${builtin ? "随安装包下发 · 离线可用" : s.url}</div>
        <div class="sub-meta"><span>${s.node_count} 节点</span><span>${s.last_error ? "更新失败" : ago(s.last_updated)}</span></div>
        <div class="sub-actions">
          <button class="ghost" data-act="refresh">更新</button>
          ${builtin ? "" : '<button class="ghost danger" data-act="remove">删除</button>'}
        </div>
      </div>`;
    card.querySelector('[data-act="refresh"]').onclick = async () => {
      try {
        applySnapshot(await invoke("refresh_subscription", { id: s.id }));
        toast("已更新节点");
      } catch (err) {
        toast(String(err));
      }
    };
    const remove = card.querySelector('[data-act="remove"]');
    if (remove) {
      remove.onclick = async () => {
        if (!confirm(`删除订阅「${s.name}」及其节点？`)) return;
        applySnapshot(await invoke("remove_subscription", { id: s.id }));
      };
    }
    list.appendChild(card);
  });
}

function sortedNodes(nodes) {
  const list = nodes.slice();
  if (state.sort === "name") list.sort((a, b) => a.name.localeCompare(b.name));
  if (state.sort === "proto") list.sort((a, b) => String(a.protocol).localeCompare(String(b.protocol)));
  return list;
}

async function loadNodes() {
  let nodes = [];
  try {
    nodes = await invoke("list_nodes", { subId: null, search: state.search, limit: 400 });
  } catch (err) {
    toast(String(err));
  }
  state.nodes = nodes;
  const list = el("node-list");
  list.innerHTML = "";
  if (!nodes.length) {
    list.innerHTML = '<div class="hint" style="padding:14px 2px">没有匹配的节点</div>';
    return;
  }
  sortedNodes(nodes).forEach((n) => {
    const item = document.createElement("div");
    item.className = "list-item";
    item.innerHTML = `
      <div class="flag">${flagOf(n.country, n.name)}</div>
      <div class="item-body">
        <div class="item-name">${n.name}</div>
        <div class="item-addr">${n.server}:${n.port}</div>
      </div>
      <div class="item-lat">${n.latency_ms && n.latency_ms > 0 ? n.latency_ms + " ms" : "—"}</div>
      <div class="item-proto">${String(n.protocol).toUpperCase()}</div>`;
    item.onclick = () => {
      state.current = n;
      renderDashboard({ subs: state.subs, node_total: state.nodes.length });
      goPage("dashboard");
      toast(`已选择 ${n.name}`);
    };
    list.appendChild(item);
  });
}

function applySnapshot(snap) {
  state.subs = snap.subs;
  renderSubs(snap);
  loadNodes().then(() => renderDashboard(snap));
}

/* ---------------- 设置 ---------------- */

const SETTINGS_KEY = "ft.settings";

const DEFAULTS = {
  theme: "跟随系统",
  monet: false,
  language: "auto",
  vpnDns: "1.1.1.1",
  bypassLan: "绕过",
  vpnAddress: "10.10.14.2",
  mtu: "1500",
  ipv6: false,
  localDns: false,
  remoteDns: "https://cloudflare-dns.com/dns-query",
  directDns: "223.5.5.5",
  domainStrategy: "AsIs",
  localPort: "10808",
  sniffing: true,
  routeOnly: false,
  smartSelect: "最低延迟",
  testUrl: "https://www.gstatic.com/generate_204",
  testConcurrency: "16",
  perApp: false,
  perAppBypass: false
};

const SECTIONS = [
  {
    title: "外观",
    items: [
      { key: "theme", label: "主题模式", type: "select", options: ["跟随系统", "深色", "浅色"], desc: "Material 3 Expressive 配色，深浅两套" },
      { key: "monet", label: "莫奈取色（动态取色）", type: "switch", desc: "从系统壁纸取主色，Android 12+ 生效" },
      { key: "language", label: "语言", type: "select", options: ["auto", "简体中文", "English"] }
    ]
  },
  {
    title: "VPN",
    items: [
      { key: "vpnDns", label: "VPN DNS", type: "text", desc: "仅支持 IPv4 / IPv6 地址" },
      { key: "bypassLan", label: "VPN 是否绕过局域网", type: "select", options: ["绕过", "不绕过"] },
      { key: "vpnAddress", label: "VPN 接口地址", type: "text" },
      { key: "mtu", label: "VPN MTU（默认 1500）", type: "text" },
      { key: "ipv6", label: "启用 IPv6", type: "switch", desc: "为 VPN 接口添加 IPv6 地址和路由" }
    ]
  },
  {
    title: "DNS 与路由",
    items: [
      { key: "localDns", label: "启用本地 DNS", type: "switch", desc: "DNS 由内核处理，绕过局域网与大陆地址时建议开启" },
      { key: "remoteDns", label: "远程 DNS", type: "text" },
      { key: "directDns", label: "直连 DNS", type: "text" },
      { key: "domainStrategy", label: "域名策略", type: "select", options: ["AsIs", "IPIfNonMatch", "IPOnDemand"] },
      { key: "__rules", label: "规则集（geosite / geoip）", type: "link", desc: "需要内核规则引擎，随下一版接入" }
    ]
  },
  {
    title: "代理与测速",
    items: [
      { key: "localPort", label: "本地代理端口", type: "text" },
      { key: "sniffing", label: "启用流量探测（Sniffing）", type: "switch", desc: "从流量中探测目标域名" },
      { key: "routeOnly", label: "启用 routeOnly", type: "switch", desc: "嗅探到的域名仅用于路由，代理目标仍为 IP" },
      { key: "smartSelect", label: "智能选择方式", type: "select", options: ["最低延迟", "最稳定"] },
      { key: "testUrl", label: "真连接延迟测试 URL", type: "text" },
      { key: "testConcurrency", label: "延迟测试并发数", type: "text" }
    ]
  },
  {
    title: "分应用",
    items: [
      { key: "perApp", label: "启用分应用", type: "switch" },
      { key: "perAppBypass", label: "绕过模式", type: "switch", desc: "开启时选中的应用不走代理" },
      { key: "__applist", label: "应用列表", type: "link", desc: "下一版读取已安装应用后开放" }
    ]
  },
  {
    title: "其他",
    items: [
      { key: "__backup", label: "备份与还原", type: "link" },
      { key: "__update", label: "检查更新", type: "link", desc: "当前 0.1.13" },
      { key: "__about", label: "关于 FluxTunnel", type: "link", desc: "Rust + Tauri 2 · GPL-3.0" }
    ]
  }
];

let settings = Object.assign({}, DEFAULTS);

function loadSettings() {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (raw) settings = Object.assign({}, DEFAULTS, JSON.parse(raw));
  } catch (e) {}
}

function saveSettings() {
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  } catch (e) {}
}

function hexToRgb(hex) {
  const h = (hex || "").replace("#", "");
  if (h.length !== 6) return null;
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function mixHex(hex, base, ratio) {
  const a = hexToRgb(hex), b = hexToRgb(base);
  if (!a || !b) return hex;
  const c = a.map((v, i) => Math.round(v * ratio + b[i] * (1 - ratio)));
  return "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
}

let monetCache = null;

function nativeAccents() {
  const bridge = window.FluxMonet;
  if (!bridge || typeof bridge.accents !== "function") return null;
  try {
    const raw = bridge.accents();
    const obj = typeof raw === "string" ? JSON.parse(raw) : raw;
    return obj && obj.primaryDark ? obj : null;
  } catch (e) {
    return null;
  }
}

function applyMonet(light) {
  const root = document.documentElement;
  const keys = ["--accent", "--accent-dim", "--on-accent"];
  if (!settings.monet) {
    keys.forEach((k) => root.style.removeProperty(k));
    return;
  }
  monetCache = monetCache || nativeAccents();
  if (!monetCache) return;
  const accent = light ? monetCache.primaryLight : monetCache.primaryDark;
  const surface = light ? "#faf8fd" : "#0e1013";
  const container = light ? mixHex(accent, surface, 0.18) : mixHex(accent, surface, 0.28);
  root.style.setProperty("--accent", accent);
  root.style.setProperty("--accent-dim", container);
  root.style.setProperty("--on-accent", light ? "#ffffff" : "#0a2236");
}

function applyTheme() {
  const mode = settings.theme;
  const light = mode === "浅色" || (mode === "跟随系统" && window.matchMedia("(prefers-color-scheme: light)").matches);
  document.body.classList.toggle("light", light);
  applyMonet(light);
  if (window.FluxMonet && typeof window.FluxMonet.setBars === "function") {
    try { window.FluxMonet.setBars(!light); } catch (e) {}
  }
}

function closePicker() {
  el("picker").classList.remove("open");
}

function openPicker(item) {
  el("picker-title").textContent = item.label;
  const box = el("picker-options");
  box.innerHTML = "";
  if (item.type === "select") {
    item.options.forEach((opt) => {
      const row = document.createElement("div");
      row.className = "picker-row" + (settings[item.key] === opt ? " active" : "");
      row.innerHTML = `<span>${opt}</span><span class="dot"></span>`;
      row.onclick = () => {
        settings[item.key] = opt;
        saveSettings();
        applyTheme();
        closePicker();
        renderSettings();
      };
      box.appendChild(row);
    });
  } else {
    const input = document.createElement("input");
    input.className = "picker-input";
    input.value = settings[item.key] || "";
    box.appendChild(input);
    const ok = document.createElement("button");
    ok.className = "primary";
    ok.textContent = "保存";
    ok.onclick = () => {
      settings[item.key] = input.value.trim();
      saveSettings();
      closePicker();
      renderSettings();
    };
    box.appendChild(ok);
  }
  el("picker").classList.add("open");
}

function renderSettings() {
  const body = el("settings-body");
  body.innerHTML = "";
  SECTIONS.forEach((section) => {
    const label = document.createElement("div");
    label.className = "group-label";
    label.textContent = section.title;
    body.appendChild(label);
    const card = document.createElement("div");
    card.className = "card list-card";
    section.items.forEach((item) => {
      const row = document.createElement("div");
      row.className = "setting-row";
      const left = document.createElement("div");
      left.className = "setting-text";
      left.innerHTML = `<div class="setting-label">${item.label}</div>${item.desc ? `<div class="setting-desc">${item.desc}</div>` : ""}`;
      row.appendChild(left);

      if (item.type === "switch") {
        const sw = document.createElement("button");
        sw.className = "switch" + (settings[item.key] ? " on" : "");
        sw.innerHTML = "<span></span>";
        sw.onclick = () => {
          settings[item.key] = !settings[item.key];
          saveSettings();
          sw.classList.toggle("on", settings[item.key]);
          if (item.key === "monet") {
            monetCache = null;
            applyTheme();
            toast(settings[item.key] ? "已按系统壁纸取色" : "已恢复默认蓝色");
          }
        };
        row.appendChild(sw);
      } else if (item.type === "select" || item.type === "text") {
        const val = document.createElement("div");
        val.className = "setting-value";
        val.textContent = settings[item.key] || "未设置";
        row.appendChild(val);
        row.onclick = () => openPicker(item);
      } else {
        const val = document.createElement("div");
        val.className = "setting-value";
        val.textContent = "›";
        row.appendChild(val);
        row.onclick = () => toast(`${item.label}：下一版接入`);
      }
      card.appendChild(row);
    });
    body.appendChild(card);
  });
}

async function boot() {
  loadSettings();
  applyTheme();

  document.querySelectorAll("nav button").forEach((b) => {
    b.onclick = () => goPage(b.dataset.page);
  });

  document.querySelectorAll("[data-go]").forEach((r) => {
    r.onclick = () => goPage(r.dataset.go);
  });

  document.querySelectorAll("[data-tool]").forEach((r) => {
    r.onclick = () => {
      const tool = r.dataset.tool;
      if (tool === "nodes") {
        goPage("nodes");
        return;
      }
      if (tool === "settings") {
        renderSettings();
        goPage("settings");
        return;
      }
      toast("这个入口会在下一版接入");
    };
  });

  el("settings-back").onclick = () => goPage("tools");
  el("nodes-back").onclick = () => goPage("tools");
  el("picker-cancel").onclick = closePicker;

  el("power-btn").onclick = () => {
    const btn = el("power-btn");
    btn.classList.toggle("on");
    const on = btn.classList.contains("on");
    el("dash-status").textContent = on ? "待接入" : "未运行";
    toast("本版未接管 VPN，连接开关为占位");
  };

  el("hdr-edit").onclick = () => toast("仪表盘布局编辑将在下一版开放");

  document.querySelectorAll("#mode-seg button").forEach((b) => {
    b.onclick = () => {
      document.querySelectorAll("#mode-seg button").forEach((x) => x.classList.remove("active"));
      b.classList.add("active");
      toast(`出站模式：${b.textContent.trim()}`);
    };
  });

  document.querySelectorAll("#node-filters button").forEach((b) => {
    b.onclick = () => {
      document.querySelectorAll("#node-filters button").forEach((x) => x.classList.remove("active"));
      b.classList.add("active");
      state.sort = b.dataset.sort;
      loadNodes();
    };
  });

  const openModal = () => el("modal").classList.add("open");
  el("add-sub").onclick = openModal;
  el("quick-add-profile").onclick = openModal;
  el("modal-cancel").onclick = () => el("modal").classList.remove("open");
  el("modal-confirm").onclick = async () => {
    const name = el("sub-name").value.trim();
    const url = el("sub-url").value.trim();
    if (!url) return;
    const btn = el("modal-confirm");
    btn.disabled = true;
    btn.textContent = "添加中…";
    try {
      const snap = await invoke("add_subscription", { name, url });
      el("modal").classList.remove("open");
      el("sub-name").value = "";
      el("sub-url").value = "";
      applySnapshot(snap);
      goPage("profiles");
    } catch (err) {
      toast(String(err));
    } finally {
      btn.disabled = false;
      btn.textContent = "添加并更新";
    }
  };

  let timer = null;
  el("node-search").oninput = (event) => {
    state.search = event.target.value.trim();
    clearTimeout(timer);
    timer = setTimeout(loadNodes, 120);
  };

  applySnapshot(await invoke("snapshot"));
}

boot();
