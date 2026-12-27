"use strict";
const $ = (id) => document.getElementById(id),
  q = $("q"),
  slash = "\\";
const send = (message) => window.chrome.webview.postMessage(message);
const icons = {
  all: "M3 4h7v7H3z M14 4h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  Folder: "M2 6q0-2 2-2h6l2 3h8q2 0 2 2v9q0 2-2 2H4q-2 0-2-2z",
  Extension: "M5 2h9l5 5v15H5z M13 2v6h6 M9 13h6 M9 17h4",
  Name: "M4 8V5h16v3 M12 5v15 M8 20h8",
  down: "M6 9l6 6 6-6",
  tree: "M4 3v15h6 M4 7h6 M11 4h9v6h-9z M11 15h9v6h-9z",
  save: "M6 4h12v17l-6-4-6 4z",
  drive: "M2 14l4-9h12l4 9v5H2z M2 14h20 M17 16.5h1",
};
function icon(k) {
  return '<svg viewBox="0 0 24 24"><path d="' + icons[k] + '"/></svg>';
}
function add(parent, tag, txt = "") {
  let e = document.createElement(tag);
  e.textContent = txt;
  parent.append(e);
  return e;
}
function btn(p, k, txt, fn) {
  let b = add(p, "button");
  if (k) b.innerHTML = icon(k);
  add(b, "span", txt);
  b.onclick = fn;
  return b;
}

let scope = "",
  daemon = false,
  service = false,
  folder = "",
  drives = [],
  sort = 0,
  dir = 1,
  selected = 0,
  results = [],
  state,
  seq = 0,
  total = 0,
  busy = false,
  timer;
let saved = [],
  current = "Carbon",
  pendingRefresh = false;
function persist() {
  send({ action: "prefs", settings: { saved, theme: current } });
}
function showSaved() {
  $("saved").replaceChildren();
  for (const str of saved) {
    let b = btn($("saved"), "save", str, () => {
      q.value = str;
      hideNav();
      render();
    });
    b.title = str;
    let x = add(b, "small", "×");
    x.title = "Remove saved search";
    x.onclick = (e) => {
      e.stopPropagation();
      saved = saved.filter((v) => v !== str);
      persist();
      showSaved();
    };
  }
}
$("save").onclick = () => {
  let v = q.value.trim();
  if (v) {
    saved = [v, ...saved.filter((s) => s !== v)].slice(0, 100);
    persist();
    showSaved();
  }
};
$("clear").onclick = () => {
  q.value = "";
  q.focus();
  render();
};
const aside = document.querySelector("aside");
$("compact").onclick = () => aside.classList.toggle("open");
function hideNav() {
  aside.classList.remove("open");
}
document.addEventListener("pointerdown", (e) => {
  if (!aside.contains(e.target) && !e.target.closest("#compact")) hideNav();
});
function indexedFolder() {
  return drives.some((d) => d.indexed && folder.toLowerCase().startsWith(d.root.toLowerCase()));
}
function locations() {
  let nav = $("nav");
  nav.replaceChildren();
  function location(icon, title, d, isService) {
    let b = btn(nav, icon, title, () => {
      scope = d;
      daemon = isService;
      hideNav();
      render();
    });
    b.title = d || (isService ? title : folder);
    b.classList.toggle("active", daemon === isService && scope === d);
  }
  if (service) {
    location("all", "All locations", "", true);
  }
  for (const d of drives) location("drive", d.kind + " (" + d.root.slice(0, 2) + ")", d.root, d.indexed);
  if (!drives.some((d) => d.root.toLowerCase() === folder.toLowerCase()))
    location(
      "Folder",
      folder.split(slash).filter(Boolean).pop() || folder,
      indexedFolder() ? folder : "",
      indexedFolder(),
    );
  btn(nav, "Folder", "Choose folder…", () => {
    hideNav();
    send({ action: "browse" });
  });
  const reload = btn(nav, "tree", "Refresh", () => {
    hideNav();
    render(true);
  });
  reload.title = "Refresh (F5)";
}
function parse(str) {
  let parts = str.trim().replaceAll("/", "\\").split(slash),
    file = parts.pop(),
    deep = parts.at(-1) === "**";
  if (deep) parts.pop();
  let dot = file.lastIndexOf("."),
    stem = dot < 0 ? file : file.slice(0, dot);
  return {
    Folder: parts.join(slash),
    Name: stem === "*" ? "" : stem,
    Extension: dot < 0 ? "" : file.slice(dot + 1),
    deep,
  };
}
function sync() {
  if (!state.Folder) state.deep = false;
  let { Folder, Name, Extension, deep } = state;
  q.value =
    (Folder ? Folder + slash + (deep ? "**\\" : "") : "") +
    (Name || (Folder || Extension ? "*" : "")) +
    (Extension ? "." + Extension : "");
  render();
}
function decode(v) {
  if (v.includes("?") || v.slice(1, -1).includes("*")) return [v, 4];
  return [v.replace(/^\*|\*$/g, ""), v.startsWith("*") ? (v.endsWith("*") ? 2 : 3) : v.endsWith("*") ? 1 : 0];
}
const field = $("field"),
  op = $("op"),
  val = $("val");
function populate() {
  let [str, num] = decode(state[field.value]);
  val.value = str;
  op.selectedIndex =
    field.value === "Name" && str && !state.Extension && !state.Folder && num === 0 ? 2 : num;
  op.disabled = false;
  $("remove").hidden = !state[field.value];
}
function openFilter(key) {
  field.value = key || ["Folder", "Name", "Extension"].find((k) => !state[k]) || "Name";
  field.disabled = !!key;
  populate();
  $("edit").showModal();
  val.select();
}
field.onchange = populate;
$("remove").onclick = () => {
  state[field.value] = "";
  $("edit").close("cancel");
  sync();
};
$("edit").onclose = () => {
  if ($("edit").returnValue === "ok") {
    let v = val.value.trim();
    if (field.value === "Extension") v = v.replace(/^\./, "");
    state[field.value] = [v, v + "*", "*" + v + "*", "*" + v, v][op.selectedIndex];
    sync();
  }
};
$("edit").oncancel = () => {
  $("edit").returnValue = "cancel";
};

let menuOpen = false,
  dirty = false,
  live = false,
  syncing = false;
function refreshResults() {
  if (menuOpen || !daemon || !dirty || busy || document.querySelector("dialog[open]")) return;
  dirty = false;
  syncing = true;
  seq++;
  request(0);
}
$("details").addEventListener("close", refreshResults);
$("edit").addEventListener("close", refreshResults);
function render(refresh = false) {
  syncing = false;
  dirty = false;
  if (refresh) pendingRefresh = true;
  state = parse(q.value);
  const { Folder, Name, Extension, deep } = state;
  locations();
  const f = $("filters");
  f.replaceChildren();
  if (/[:|"!<>]/.test(q.value) || q.value.startsWith(slash) || /\s/.test(q.value)) {
    add(f, "small", "Advanced search · edit the expression above");
  } else {
    for (let key of ["Folder", "Name", "Extension"])
      if (state[key]) {
        let [str, num] = decode(state[key]);
        if (key === "Name" && !Folder && !Extension && num === 0) num = 2;
        let b = btn(f, key, key + " " + op.options[num].text, () => openFilter(key));
        add(b, "b", str || "*");
        b.insertAdjacentHTML("beforeend", icon("down"));
      }
    if (Folder) {
      let b = btn(f, "tree", deep ? "Include subfolders" : "Direct only", () => {
        state.deep = !deep;
        sync();
      });
      b.insertAdjacentHTML("beforeend", icon("down"));
    }
    btn(f, "", "＋ Filter", () => openFilter());
  }
  $("scope").textContent = scope || (daemon ? "All locations" : folder);
  $("scope").title = $("scope").textContent;
  $("head").replaceChildren();
  ["Name", "Folder path", "Size", "Modified"].forEach((t, i) =>
    btn($("head"), "", t + (i === sort ? (dir === 1 ? " ↑" : " ↓") : ""), () => {
      dir = sort === i ? -dir : 1;
      sort = i;
      render();
    }),
  );
  clearTimeout(timer);
  seq++;
  busy = true;
  total = 0;
  selected = 0;
  results = [];
  $("rows").replaceChildren();
  $("rows").scrollTop = 0;
  $("status").textContent = "";
  $("count").textContent = "Searching…";
  $("health").textContent = "Searching…";
  timer = setTimeout(() => {
    request(0, pendingRefresh);
    pendingRefresh = false;
  }, 60);
}
function request(offset, refresh = false) {
  busy = true;
  send({
    action: "search",
    daemon,
    scope,
    sort,
    dir,
    refresh,
    query: q.value.trim().replaceAll("/", "\\"),
    offset,
    loaded: syncing ? results.length : 0,
    id: seq,
  });
}
function size(n) {
  if (n == null) return "—";
  let unit = 0;
  while (n >= 1024 && unit < 4) {
    n /= 1024;
    unit++;
  }
  return n.toLocaleString("en-US", { maximumFractionDigits: 1 }) + " " + ["B", "KB", "MB", "GB", "TB"][unit];
}
function date(ms) {
  if (ms == null) return "—";
  const d = new Date(ms),
    today = new Date(),
    yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString())
    return "Today, " + d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}
function paintRow(record, i) {
  let [name, path, bytes, time, isDir] = record;
  let r = add($("rows"), "button");
  r.className = "row";
  r.onclick = () => choose(i);
  r.ondblclick = () => detail(i);
  r.oncontextmenu = (e) => {
    e.preventDefault();
    contextMenu(i, e.shiftKey, false);
  };
  let n = add(r, "span"),
    doc = add(n, "em");
  doc.className = "doc";
  doc.dataset.ext = isDir
    ? "DIR"
    : name.includes(".")
      ? name.split(".").pop().toUpperCase().slice(0, 4)
      : "FILE";
  n.append(name);
  n.title = name;
  const cell = add(r, "span"),
    p = add(cell, "bdi");
  cell.title = path;
  let sub = decode(state.Folder)[0],
    idx = path.toLowerCase().lastIndexOf(sub.toLowerCase());
  if (sub && idx >= 0) {
    p.append(path.slice(0, idx));
    add(p, "mark", path.slice(idx, idx + sub.length));
    p.append(path.slice(idx + sub.length));
  } else p.textContent = path;
  add(r, "span", size(bytes));
  add(r, "span", date(time));
}
function choose(i) {
  const list = $("rows");
  list.children[selected]?.classList.remove("selected");
  selected = Math.max(0, Math.min(results.length - 1, i));
  if (results.length) list.children[selected]?.classList.add("selected");
  $("status").textContent = results.length ? "1 selected  ·  " + results[selected][0] : "No files selected";
}
function contextMenu(i, extended, keyboard) {
  if (menuOpen || !results[i]) return;
  choose(i);
  const [name, parent] = results[i];
  let point;
  if (keyboard) {
    const row = $("rows").children[i];
    row.scrollIntoView({ block: "nearest", behavior: "instant" });
    const rect = row.getBoundingClientRect();
    point = [rect.left + 32, rect.bottom - 4].map((n) => Math.round(n * devicePixelRatio));
  }
  menuOpen = true;
  send({ action: "context", id: seq, index: i, name, parent, point, extended });
}
$("cancelRename").onclick = () => $("rename").close("cancel");
$("rename").onclose = () => {
  const name = $("rename").returnValue === "ok" ? $("newName").value : null;
  menuOpen = name !== null;
  send({ action: "rename", name });
  refreshResults();
};
function detail(i) {
  if (!results[i]) return;
  choose(i);
  const d = $("details"),
    [name, path, bytes, time] = results[i];
  d.querySelector("strong").textContent = name;
  d.querySelector("p").textContent = [path, size(bytes), date(time)].join(" · ");
  d.showModal();
}
$("closeDetails").onclick = () => $("details").close();
$("locate").onclick = () => {
  send({ action: "reveal", id: seq, index: selected });
  $("details").close();
};
function more() {
  const r = $("rows");
  if (!busy && results.length < total && r.scrollTop + r.clientHeight > r.scrollHeight - 400)
    request(results.length);
}
$("rows").onscroll = more;
q.oninput = () => render();
document.onkeydown = (e) => {
  if (document.querySelector("dialog[open]")) return;
  if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
    e.preventDefault();
    contextMenu(selected, false, true);
    return;
  }
  if (e.key === "F5") {
    e.preventDefault();
    render(true);
  }
  if (e.ctrlKey && e.key === "k") {
    e.preventDefault();
    q.focus();
    q.select();
  }
  if (e.key === "Escape") hideNav();
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    choose(selected + (e.key === "ArrowDown" ? 1 : -1));
    $("rows").children[selected]?.scrollIntoView({ block: "nearest" });
  }
  if (e.key === "Enter" && e.target.tagName !== "BUTTON") detail(selected);
};
const palette = add(document.querySelector("aside"), "div");
palette.id = "palette";
const caption = add(palette, "small");
function theme(name) {
  document.body.dataset.theme = name;
  caption.textContent = name;
  for (let b of palette.querySelectorAll("button")) b.setAttribute("aria-pressed", String(b.title === name));
  current = name;
  persist();
}
for (let [name, color] of Object.entries({ Carbon: "#f6bf66", Paper: "#35957b", Arctic: "#489aee" })) {
  let b = add(palette, "button");
  b.title = name;
  b.setAttribute("aria-label", name);
  add(b, "b").style.background = color;
  b.onclick = () => theme(name);
}
const narrow = matchMedia("(max-width:940px)");
function placePalette() {
  if (narrow.matches) $("save").after(palette);
  else document.querySelector("aside footer").before(palette);
}
narrow.onchange = placePalette;
placePalette();

window.chrome.webview.addEventListener("message", ({ data: m }) => {
  if (m.menu) {
    menuOpen = false;
    if (m.menu === "rename") {
      const field = $("newName");
      $("rename").returnValue = "cancel";
      field.value = m.name;
      $("rename").showModal();
      field.focus();
      const dot = m.name.lastIndexOf(".");
      field.setSelectionRange(0, !results[m.index]?.[4] && dot > 0 ? dot : m.name.length);
      return;
    }
    if (m.menu === "error") $("status").textContent = m.message;
    if (m.menu === "changed" || m.menu === "done") {
      if (!daemon) {
        if (m.menu === "changed") render(true);
        return;
      }
      dirty = true;
    }
    refreshResults();
    return;
  }
  if (typeof m.live === "boolean") {
    live = m.live;
    if (daemon) {
      if (live) {
        dirty = true;
        refreshResults();
      } else $("health").textContent = "Reconnecting…";
    }
    return;
  }
  if (m.start) {
    live = m.watching;
    service = m.service;
    drives = m.drives;
    folder = m.folder;
    daemon = m.daemon;
    if (!daemon) scope = drives.find((d) => d.root.toLowerCase() === folder.toLowerCase())?.root || "";
    q.value = m.query;
    saved = Array.isArray(m.settings.saved) ? m.settings.saved.filter((v) => typeof v === "string") : [];
    showSaved();
    theme(["Carbon", "Arctic", "Paper"].includes(m.settings.theme) ? m.settings.theme : "Carbon");
    render();
    return;
  }
  if (m.drives) {
    drives = m.drives;
    if (scope && !drives.some((d) => scope.toLowerCase().startsWith(d.root.toLowerCase()))) {
      scope = "";
      daemon = false;
      render(true);
    } else locations();
    return;
  }
  if (m.folder) {
    folder = m.folder;
    daemon = indexedFolder();
    scope = daemon ? folder : drives.find((d) => d.root.toLowerCase() === folder.toLowerCase())?.root || "";
    render(true);
    return;
  }
  if (m.id !== seq) return;
  busy = false;
  if (m.error) {
    syncing = false;
    $("rows").replaceChildren();
    results = [];
    total = 0;
    $("count").textContent = "Search failed";
    $("health").textContent = "Unavailable";
    add($("rows"), "p", m.error);
    return;
  }
  $("health").textContent = m.note || (daemon ? (live ? "Live index" : "Index connected") : "Folder indexed");
  total = m.total;
  $("count").textContent =
    total.toLocaleString("en-US") +
    (state.Extension ? (total === 1 ? " file" : " files") : total === 1 ? " result" : " results");
  const before = syncing ? results[selected] : null;
  const scroll = $("rows").scrollTop;
  const unchanged = syncing && JSON.stringify(m.rows) === JSON.stringify(results) && results.length;
  syncing = false;
  if (unchanged) {
    refreshResults();
    return;
  }
  if (!m.offset) {
    results = [];
    $("rows").replaceChildren();
  }
  for (const row of m.rows) {
    paintRow(row, results.length);
    results.push(row);
  }
  if (!total) add($("rows"), "p", "No matches. Try a different folder or remove a filter.");
  if (!m.rows.length) total = results.length;
  if (before) {
    const same = results.findIndex((r) => r[0] === before[0] && r[1] === before[1]);
    if (same >= 0) selected = same;
    $("rows").scrollTop = scroll;
  }
  choose(selected);
  more();
  refreshResults();
});
send({ action: "start" });
