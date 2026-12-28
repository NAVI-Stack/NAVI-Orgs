// Pure mapping from a shell Snapshot (design B2.4) to what the page renders (design B2.5).
// Target shape: { kind: "local" } | { kind: "remote", url }.

export const COPY = Object.freeze({
  startingBody: "The first start can take a few minutes.",
  localStopped: "The local server stopped.",
  otherServers: "Other servers",
  startLocal: "Start local server",
  connectLocal: "Connect to local server",
  startingLocal: "Starting local server…",
  connecting: "Connecting…",
  connect: "Connect",
  remove: "Remove",
  addServer: "Add server",
  serverAddress: "Server address",
  serverPlaceholder: "https://paperclip.example.com",
  invalidUrl: "Enter an address like https://paperclip.example.com.",
  unreachableForm: "Can't reach that server.",
  connected: "Connected",
  running: "Running",
  cantReach: "Can't reach",
  serversTab: "Servers",
  settingsTab: "Settings",
  autoStartLocal: "Start or connect to the local server when the app opens",
  stopLocalOnClose: "Stop the local server when the app closes",
});

export function hostOf(url) {
  try {
    return new URL(url).host || String(url);
  } catch {
    return String(url);
  }
}

function targetLabel(target) {
  if (!target) return "server";
  return target.kind === "local" ? "local server" : hostOf(target.url);
}

function formErrorText(formError) {
  if (!formError) return null;
  if (formError.kind === "invalid-url") return COPY.invalidUrl;
  if (formError.kind === "unreachable") return COPY.unreachableForm;
  return formError.message ?? null;
}

/**
 * The form error text to announce: only while the form is open and the error was not dismissed
 * by collapsing the form. Returns "" otherwise.
 */
export function visibleFormError({ formOpen, formError, dismissed }) {
  return formOpen && formError && !dismissed ? formError : "";
}

/** The two switches of the Settings tab (decision 23). Missing settings count as on, the default. */
function settingsRows(snapshot) {
  const settings = snapshot.settings ?? {};
  return [
    { key: "autoStartLocal", label: COPY.autoStartLocal, checked: settings.autoStartLocal !== false },
    { key: "stopLocalOnClose", label: COPY.stopLocalOnClose, checked: settings.stopLocalOnClose !== false },
  ];
}

function resolveView(snapshot, windowLabel) {
  if (windowLabel === "servers") return "manager";
  // "connected" is never rendered by the shell page; fall back to the manager.
  return snapshot.view === "connected" ? "manager" : snapshot.view;
}

function localAction(snapshot, busy) {
  const status = snapshot.local?.status;
  if (status === "running") {
    return { kind: "connect", label: COPY.connectLocal, disabled: busy, connecting: opTargetsLocal(snapshot) };
  }
  return { kind: "start", label: COPY.startLocal, disabled: busy, connecting: false };
}

function opTargetsLocal(snapshot) {
  return snapshot.op?.target?.kind === "local";
}

function withConnecting(action) {
  return action.connecting ? { ...action, label: COPY.connecting } : action;
}

function serverRows(snapshot, busy) {
  return (snapshot.servers ?? []).map((server) => {
    const host = server.host || hostOf(server.url);
    const targeted = snapshot.op?.target?.kind === "remote" && snapshot.op.target.url === server.url;
    const status = server.current ? COPY.connected : server.lastAttemptFailed ? COPY.cantReach : null;
    return {
      url: server.url,
      host,
      current: Boolean(server.current),
      status,
      connectLabel: targeted && snapshot.op.kind === "connect" ? COPY.connecting : COPY.connect,
      connectDisabled: busy,
      removeLabel: COPY.remove,
      removeAriaLabel: `Remove ${host}`,
      removeDisabled: false,
    };
  });
}

function localRow(snapshot, busy) {
  const local = snapshot.local ?? { status: "stopped" };
  const current = snapshot.current?.kind === "local";
  const row = { status: null, action: null, details: null };
  switch (local.status) {
    case "starting":
      row.status = COPY.startingLocal;
      break;
    case "running":
      if (current) {
        row.status = COPY.connected;
      } else {
        row.status = COPY.running;
        row.action = withConnecting(localAction(snapshot, busy));
      }
      break;
    case "failed":
      row.status = `Didn't start: ${local.message ?? "It stopped during startup."}`;
      row.details = local.details?.length ? [...local.details] : null;
      row.action = withConnecting({ kind: "start", label: COPY.startLocal, disabled: busy, connecting: false });
      break;
    default:
      row.action = withConnecting({ kind: "start", label: COPY.startLocal, disabled: busy, connecting: false });
  }
  return row;
}

function unreachable(snapshot, busy) {
  const failure = snapshot.failure ?? { reason: "remote-unreachable" };
  const all = snapshot.servers ?? [];
  const failedUrl = snapshot.target?.kind === "remote" ? snapshot.target.url : null;
  let heading = "Can't reach server";
  let body = null;
  let details = null;
  let others = all;
  if (failure.reason === "remote-unreachable") {
    body = `${targetLabel(snapshot.target)} isn't responding.`;
    others = all.filter((server) => server.url !== failedUrl);
  } else if (failure.reason === "local-stopped") {
    body = COPY.localStopped;
  } else {
    heading = "Local server didn't start";
    body = failure.message ?? "It stopped during startup.";
    details = failure.details?.length ? [...failure.details] : null;
  }
  const action = withConnecting(localAction(snapshot, busy));
  return {
    heading,
    body,
    showCharacter: true,
    details,
    otherServers: others.map((server) => {
      const host = server.host || hostOf(server.url);
      const targeted = snapshot.op?.target?.kind === "remote" && snapshot.op.target.url === server.url;
      return {
        url: server.url,
        host,
        label: targeted && snapshot.op.kind === "connect" ? COPY.connecting : host,
        disabled: busy,
      };
    }),
    localAction: action,
    showAddServer: true,
  };
}

export function viewModel(snapshot, windowLabel) {
  const view = resolveView(snapshot, windowLabel);
  const busy = Boolean(snapshot.op);
  const base = {
    view,
    heading: "",
    body: null,
    showCharacter: false,
    details: null,
    otherServers: [],
    localAction: null,
    localRow: null,
    serverRows: [],
    tab: snapshot.tab === "settings" ? "settings" : "servers",
    tabs: [],
    settingsRows: [],
    showAddServer: false,
    addServer: {
      label: COPY.addServer,
      inputLabel: COPY.serverAddress,
      placeholder: COPY.serverPlaceholder,
      submitLabel: snapshot.op?.kind === "add" ? COPY.connecting : COPY.connect,
      submitDisabled: busy,
    },
    formError: formErrorText(snapshot.formError),
    busy,
  };

  switch (view) {
    case "connecting":
      return { ...base, heading: `Connecting to ${targetLabel(snapshot.target)}…` };
    case "starting":
      return { ...base, heading: COPY.startingLocal, body: COPY.startingBody };
    case "unreachable":
      return { ...base, ...unreachable(snapshot, busy) };
    default: {
      const tab = base.tab;
      const tabs = [
        { id: "servers", label: COPY.serversTab, selected: tab === "servers" },
        { id: "settings", label: COPY.settingsTab, selected: tab === "settings" },
      ];
      if (tab === "settings") {
        return { ...base, view: "manager", heading: COPY.settingsTab, tabs, settingsRows: settingsRows(snapshot) };
      }
      return {
        ...base,
        view: "manager",
        heading: COPY.serversTab,
        tabs,
        localRow: localRow(snapshot, busy),
        serverRows: serverRows(snapshot, busy),
        showAddServer: true,
      };
    }
  }
}
