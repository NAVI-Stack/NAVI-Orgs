import test from "node:test";
import assert from "node:assert/strict";
import { viewModel, visibleFormError } from "./view-model.mjs";

const remote = "https://paperclip.example.com/";
const other = "https://other.example.com/";
const local = (status = "stopped") => ({ status });

test("renders connecting and starting views", () => {
  const connecting = viewModel({ view: "connecting", target: { kind: "remote", url: remote } });
  assert.equal(connecting.view, "connecting");
  assert.equal(connecting.heading, "Connecting to paperclip.example.com…");
  const starting = viewModel({ view: "starting", local: local("starting") });
  assert.equal(starting.heading, "Starting local server…");
  assert.equal(starting.body, "The first start can take a few minutes.");
});

test("renders remote unreachable options and filters the failed server", () => {
  const model = viewModel({
    view: "unreachable",
    target: { kind: "remote", url: remote },
    failure: { reason: "remote-unreachable" },
    servers: [{ url: remote, host: "paperclip.example.com" }, { url: other, host: "other.example.com" }],
    local: local("stopped"),
  });
  assert.equal(model.heading, "Can't reach server");
  assert.equal(model.body, "paperclip.example.com isn't responding.");
  assert.deepEqual(model.otherServers.map((server) => server.url), [other]);
  assert.deepEqual(model.localAction, { kind: "start", label: "Start local server", disabled: false, connecting: false });
  assert.equal(model.showAddServer, true);
});

test("renders local stopped, failed, and local-stopped unreachable states", () => {
  const failed = viewModel({ view: "manager", local: { status: "failed", message: "Exit 1", details: ["tail"] } });
  assert.equal(failed.localRow.status, "Didn't start: Exit 1");
  assert.deepEqual(failed.localRow.details, ["tail"]);
  assert.equal(failed.localRow.action.label, "Start local server");
  const stopped = viewModel({ view: "unreachable", failure: { reason: "local-stopped" }, local: local("stopped") });
  assert.equal(stopped.body, "The local server stopped.");
  assert.equal(stopped.localAction.label, "Start local server");
});

test("uses Connect to local server for a running local server", () => {
  const manager = viewModel({ view: "manager", local: local("running"), current: null });
  assert.deepEqual(manager.localRow, {
    status: "Running",
    action: { kind: "connect", label: "Connect to local server", disabled: false, connecting: false },
    details: null,
  });
  const current = viewModel({ view: "manager", local: local("running"), current: { kind: "local" } });
  assert.equal(current.localRow.status, "Connected");
  assert.equal(current.localRow.action, null);
});

test("renders manager remote rows and remove labels", () => {
  const model = viewModel({
    view: "manager",
    servers: [
      { url: remote, host: "paperclip.example.com", current: true },
      { url: other, lastAttemptFailed: true },
    ],
    local: local("stopped"),
  });
  assert.equal(model.view, "manager");
  assert.equal(model.serverRows[0].status, "Connected");
  assert.equal(model.serverRows[1].status, "Can't reach");
  assert.equal(model.serverRows[1].removeAriaLabel, "Remove other.example.com");
  assert.equal(model.serverRows[1].connectLabel, "Connect");
});

test("busy operations disable connect/add/local but keep remove enabled", () => {
  const model = viewModel({
    view: "manager",
    local: local("running"),
    servers: [{ url: remote }],
    op: { kind: "connect", target: { kind: "remote", url: remote } },
  });
  assert.equal(model.busy, true);
  assert.equal(model.addServer.submitLabel, "Connect");
  assert.equal(model.addServer.submitDisabled, true);
  assert.equal(model.localRow.action.disabled, true);
  assert.equal(model.serverRows[0].connectLabel, "Connecting…");
  assert.equal(model.serverRows[0].connectDisabled, true);
  assert.equal(model.serverRows[0].removeDisabled, false);
});

test("shows form errors from data and maps the servers window to manager", () => {
  const invalid = viewModel({ view: "manager", formError: { kind: "invalid-url" } });
  assert.equal(invalid.formError, "Enter an address like https://paperclip.example.com.");
  const unreachable = viewModel({ view: "manager", formError: { kind: "unreachable" } });
  assert.equal(unreachable.formError, "Can't reach that server.");
  assert.equal(viewModel({ view: "starting" }, "servers").view, "manager");
});

test("hides a form error after collapse and renders both settings switches", () => {
  assert.equal(visibleFormError({ formOpen: true, formError: "x", dismissed: false }), "x");
  assert.equal(visibleFormError({ formOpen: false, formError: "x", dismissed: false }), "");
  assert.equal(visibleFormError({ formOpen: true, formError: "x", dismissed: true }), "");

  const servers = viewModel({ view: "manager", local: local("stopped") });
  assert.deepEqual(servers.tabs, [
    { id: "servers", label: "Servers", selected: true },
    { id: "settings", label: "Settings", selected: false },
  ]);
  assert.equal(servers.heading, "Servers");
  assert.ok(servers.localRow);
  assert.equal(servers.showAddServer, true);

  const settings = viewModel({ view: "manager", tab: "settings", settings: { autoStartLocal: false, stopLocalOnClose: true } });
  assert.equal(settings.heading, "Settings");
  assert.equal(settings.localRow, null);
  assert.equal(settings.showAddServer, false);
  assert.deepEqual(settings.settingsRows, [
    { key: "autoStartLocal", label: "Start or connect to the local server when the app opens", checked: false },
    { key: "stopLocalOnClose", label: "Stop the local server when the app closes", checked: true },
  ]);
  assert.deepEqual(viewModel({ view: "manager", tab: "settings" }).settingsRows.map((row) => row.checked), [true, true]);
  assert.equal(viewModel({ view: "manager" }).tab, "servers");
});
