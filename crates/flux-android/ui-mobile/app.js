const invoke = window.__TAURI__.core.invoke;

const state = { subs: [], nodes: [], activePage: "dashboard", search: "" };

const PAGE_TITLE = { dashboard: "仪表盘", profiles: "配置", tools: "工具" };

function el(id) {
  return document.getElementById(id);
}

function flags(country) {
  if (!country || country.length !== 2) return "🌐";
  const code = country.toUpperCase();
  return String.fromCodePoint(
    0x1f1e6 + code.charCodeAt(0) - 65,
    0x1f1e6 + code.charCodeAt(1) - 65
  );
}

function switchPage(page) {
  state.activePage = page;
  document.querySelectorAll(".page").forEach((p) => p.classList.remove("active"));
  el(`page-${page}`).classList.add("active");
  document.querySelectorAll("nav button").forEach((b) => {
    b.classList.toggle("active", b.dataset.page === page);
  });
  el("title").textContent = PAGE_TITLE[page];
}

function renderDashboard(snap) {
  el("dash-nodes").textContent = snap.node_total;
  el("dash-subs").textContent = snap.subs.length;
  const live = snap.subs.find((s) => s.source === "builtin");
  el("dash-status").textContent = "未运行";
  if (live) el("dash-status").title = live.name;
}

function renderSubs(snap) {
  const list = el("sub-list");
  list.innerHTML = "";
  snap.subs.forEach((s) => {
    const card = document.createElement("div");
    card.className = "card";
    card.innerHTML = `
      <div class="row">
        <div class="sub-title">${s.name}</div>
        <div class="pill">${s.source === "builtin" ? "内置" : "远程"}</div>
      </div>
      <div class="sub-url">${s.url}</div>
      <div class="meta">
        <div>${s.node_count} 节点</div>
        <div>${s.last_error ? "更新失败" : "可用"}</div>
      </div>
      <div class="actions">
        <button class="ghost" data-act="refresh">更新</button>
        ${s.source === "builtin" ? "" : '<button class="ghost danger" data-act="remove">删除</button>'}
      </div>`;
    card.querySelector('[data-act="refresh"]').onclick = async () => {
      try {
        const fresh = await invoke("refresh_subscription", { id: s.id });
        applySnapshot(fresh);
      } catch (err) {
        alert(String(err));
      }
    };
    const remove = card.querySelector('[data-act="remove"]');
    if (remove) {
      remove.onclick = async () => {
        if (!confirm(`删除订阅「${s.name}」及其节点？`)) return;
        const fresh = await invoke("remove_subscription", { id: s.id });
        applySnapshot(fresh);
      };
    }
    list.appendChild(card);
  });
}

async function loadNodes() {
  const nodes = await invoke("list_nodes", {
    subId: null,
    search: state.search,
    limit: 400,
  });
  state.nodes = nodes;
  const list = el("node-list");
  list.innerHTML = "";
  if (!nodes.length) {
    list.innerHTML = '<div class="hint" style="padding:14px 0">没有匹配的节点</div>';
    return;
  }
  nodes.forEach((n) => {
    const item = document.createElement("div");
    item.className = "list-item";
    item.innerHTML = `
      <div class="flag">${flags(n.country)}</div>
      <div>
        <div class="item-name">${n.name}</div>
        <div class="item-addr">${n.server}:${n.port}</div>
      </div>
      <div class="item-proto">${String(n.protocol).toUpperCase()}</div>`;
    list.appendChild(item);
  });
}

function applySnapshot(snap) {
  state.subs = snap.subs;
  renderDashboard(snap);
  renderSubs(snap);
  loadNodes();
}

async function boot() {
  document.querySelectorAll("nav button").forEach((b) => {
    b.onclick = () => switchPage(b.dataset.page);
  });

  el("add-sub").onclick = () => el("modal").classList.add("open");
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
      switchPage("profiles");
    } catch (err) {
      alert(String(err));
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

  const snap = await invoke("snapshot");
  applySnapshot(snap);
}

boot();
