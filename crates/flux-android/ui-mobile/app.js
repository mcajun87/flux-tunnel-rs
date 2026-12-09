const invoke = window.__TAURI__.core.invoke;

const state = { subs: [], nodes: [], current: null, search: "", sort: "default", page: "dashboard" };

const TITLES = { dashboard: "仪表盘", profiles: "配置", tools: "工具", nodes: "节点" };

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

async function boot() {
  document.querySelectorAll("nav button").forEach((b) => {
    b.onclick = () => goPage(b.dataset.page);
  });

  document.querySelectorAll("[data-go]").forEach((r) => {
    r.onclick = () => goPage(r.dataset.go);
  });

  document.querySelectorAll("[data-tool]").forEach((r) => {
    r.onclick = () => {
      if (r.dataset.tool === "nodes") {
        goPage("nodes");
        return;
      }
      toast("这个入口会在下一版接入");
    };
  });

  el("nodes-back").onclick = () => goPage("tools");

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
