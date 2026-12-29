// Shell page: renders the view model and talks to Rust through commands only (never `listen`).
import { viewModel, visibleFormError } from "./view-model.mjs";

const tauri = window.__TAURI__;
const invoke = tauri.core.invoke;
const currentWindow = tauri.window.getCurrentWindow();
const windowLabel = currentWindow.label;

const app = document.getElementById("app");
const status = document.getElementById("status");
const template = document.getElementById("offline-character");

let snapshot = null;
let formOpen = false;
// Collapsing the form dismisses the error it showed, so reopening it shows no stale message (AC-5).
let errorDismissed = false;
let viewKey = null;

function collapseForm() {
  formOpen = false;
  errorDismissed = Boolean(snapshot?.formError);
}

function el(tag, props = {}, children = []) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "text") node.textContent = value;
    else if (key === "class") node.className = value;
    else if (key === "onclick") node.addEventListener("click", value);
    else if (key === "onsubmit") node.addEventListener("submit", value);
    else if (key in node && key !== "list") node[key] = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  for (const child of children) if (child) node.append(child);
  return node;
}

function button(text, disabled, onclick, focusKey, extra = {}) {
  return el("button", { type: "button", text, disabled, onclick, "data-focus": focusKey, ...extra });
}

function swallow(promise) {
  // Busy/closing rejections are already reflected in the disabled UI; state arrives through watch_state.
  return Promise.resolve(promise).catch(() => {});
}

const connectTo = (target) => swallow(invoke("connect", { target }));
const connectRemote = (url) => connectTo({ kind: "remote", url });
const removeServer = (url) => swallow(invoke("remove_server", { url }));
const setTab = (tab) => swallow(invoke("set_tab", { tab }));
const setSetting = (key, value) => swallow(invoke("set_settings", { patch: { [key]: value } }));

function localButton(action, focusKey) {
  if (!action) return null;
  return button(action.label, action.disabled, () => connectTo({ kind: "local" }), focusKey);
}

function details(lines) {
  if (!lines) return null;
  return el("details", { class: "shell-details" }, [
    el("summary", { text: "Details" }),
    el("pre", { text: lines.join("\n") }),
  ]);
}

function addServerSection(model) {
  const open = button(model.addServer.label, false, () => {
    formOpen = true;
    render();
    app.querySelector("#server-address")?.focus();
  }, "add-open", { "aria-expanded": "false" });
  if (!formOpen) return el("div", { class: "shell-section" }, [open]);

  const input = el("input", {
    id: "server-address",
    name: "server-address",
    type: "text",
    inputMode: "url",
    placeholder: model.addServer.placeholder,
    autocomplete: "off",
    spellcheck: false,
  });
  const form = el("form", { class: "shell-form", onsubmit: (event) => {
    event.preventDefault();
    if (model.addServer.submitDisabled) return;
    errorDismissed = false;
    swallow(invoke("add_server", { input: input.value }));
  } }, [
    el("label", { for: "server-address", text: model.addServer.inputLabel }),
    input,
    button(model.addServer.submitLabel, model.addServer.submitDisabled, null, "add-submit", { type: "submit" }),
  ]);
  return el("div", { class: "shell-section" }, [form]);
}

function serverList(model) {
  const items = model.serverRows.map((row) =>
    el("li", { class: "shell-row" }, [
      el("div", { class: "shell-row-main" }, [
        el("span", { class: "shell-row-name", text: row.host }),
        row.status ? el("span", { class: "shell-row-status", text: row.status }) : null,
      ]),
      el("div", { class: "shell-row-actions" }, [
        button(row.connectLabel, row.connectDisabled, () => connectRemote(row.url), `connect:${row.url}`),
        button(row.removeLabel, row.removeDisabled, () => removeServer(row.url), `remove:${row.url}`, {
          "aria-label": row.removeAriaLabel,
        }),
      ]),
    ]),
  );
  return el("ul", { class: "shell-list" }, items);
}

function localRowNode(row) {
  return el("div", { class: "shell-row" }, [
    el("div", { class: "shell-row-main" }, [
      el("span", { class: "shell-row-name", text: "Local server" }),
      row.status ? el("span", { class: "shell-row-status", text: row.status }) : null,
      details(row.details),
    ]),
    el("div", { class: "shell-row-actions" }, [localButton(row.action, "local")]),
  ]);
}

// Arrow keys, Home and End move between tabs (WAI-ARIA tabs pattern, automatic activation).
function onTabKeydown(event, tabs) {
  const current = tabs.findIndex((tab) => tab.selected);
  const last = tabs.length - 1;
  const next = { ArrowRight: current + 1, ArrowLeft: current - 1, Home: 0, End: last }[event.key];
  if (next === undefined || tabs.length === 0) return;
  event.preventDefault();
  const target = tabs[(next + tabs.length) % tabs.length];
  event.currentTarget.querySelector(`[data-focus="tab:${target.id}"]`)?.focus();
  if (!target.selected) setTab(target.id);
}

function tabBar(model) {
  return el(
    "div",
    {
      class: "shell-tabs",
      role: "tablist",
      "aria-label": "Servers window",
      onkeydown: (event) => onTabKeydown(event, model.tabs),
    },
    model.tabs.map((tab) =>
      el("button", {
        type: "button",
        role: "tab",
        text: tab.label,
        "aria-selected": tab.selected ? "true" : "false",
        tabIndex: tab.selected ? 0 : -1,
        "data-focus": `tab:${tab.id}`,
        onclick: () => setTab(tab.id),
      }),
    ),
  );
}

function settingsList(model) {
  return el(
    "div",
    { class: "shell-settings", role: "tabpanel" },
    model.settingsRows.map((row) => {
      const id = `setting-${row.key}`;
      const input = el("input", { id, type: "checkbox", role: "switch", checked: row.checked, "data-focus": id });
      input.addEventListener("change", () => setSetting(row.key, input.checked));
      return el("label", { class: "shell-setting", for: id }, [input, el("span", { text: row.label })]);
    }),
  );
}

function build(model) {
  const nodes = [];
  if (model.showCharacter && template) nodes.push(template.content.cloneNode(true));
  nodes.push(el("h1", { id: "shell-title", tabIndex: -1, text: model.heading }));
  if (model.body) nodes.push(el("p", { text: model.body }));

  if (model.view === "unreachable") {
    nodes.push(details(model.details));
    if (model.otherServers.length > 0) {
      nodes.push(
        el("div", { class: "shell-section" }, [
          el("h2", { text: "Other servers" }),
          ...model.otherServers.map((server) =>
            button(server.label, server.disabled, () => connectRemote(server.url), `other:${server.url}`),
          ),
        ]),
      );
    }
    nodes.push(localButton(model.localAction, "local"));
  } else if (model.view === "manager") {
    nodes.push(tabBar(model));
    if (model.tab === "settings") {
      nodes.push(settingsList(model));
    } else {
      nodes.push(localRowNode(model.localRow));
      if (model.serverRows.length > 0) nodes.push(serverList(model));
    }
  }
  if (model.showAddServer) nodes.push(addServerSection(model));
  return nodes.filter(Boolean);
}

function render() {
  if (!snapshot) return;
  const model = viewModel(snapshot, windowLabel);
  const key = `${model.view}|${model.heading}|${snapshot.failure?.reason ?? ""}`;
  const viewChanged = key !== viewKey;
  if (viewChanged) collapseForm();
  if (!snapshot.formError) errorDismissed = false; // the next error is new

  const active = document.activeElement;
  const focusKey = active?.getAttribute?.("data-focus") ?? null;
  const typed = document.getElementById("server-address")?.value ?? "";
  const hadInputFocus = active?.id === "server-address";

  app.replaceChildren(...build(model));

  const input = document.getElementById("server-address");
  if (input) {
    input.value = typed;
    if (hadInputFocus) input.focus();
  }
  status.textContent = visibleFormError({ formOpen, formError: model.formError, dismissed: errorDismissed });

  viewKey = key;
  // Switching tabs changes the heading; keep focus in the tablist on the selected tab.
  const selectedTab = focusKey?.startsWith("tab:") ? app.querySelector(`[data-focus="tab:${model.tab}"]`) : null;
  if (selectedTab) {
    selectedTab.focus();
  } else if (viewChanged) {
    document.getElementById("shell-title")?.focus();
  } else if (focusKey && !hadInputFocus) {
    for (const node of app.querySelectorAll("[data-focus]")) {
      if (node.getAttribute("data-focus") === focusKey && !node.disabled) node.focus();
    }
  }
}

document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  if (formOpen) {
    collapseForm();
    render();
    app.querySelector('[data-focus="add-open"]')?.focus();
  } else if (windowLabel === "servers") {
    swallow(currentWindow.close());
  }
});

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function watch() {
  let since = 0;
  for (;;) {
    let next;
    try {
      next = await invoke("watch_state", { since });
    } catch {
      await sleep(1000);
      continue;
    }
    if (next === null || next === undefined) return; // main left the shell page
    since = next.version;
    snapshot = next;
    render();
  }
}

watch();
