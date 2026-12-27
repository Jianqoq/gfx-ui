import assert from "node:assert/strict";
import test from "node:test";
import { readThemeSnapshot, saveThemePreference, subscribeThemeSnapshots, themeChangeEvent } from "../app/docs-theme.ts";

test("only an absent preference selects the system default", () => {
  const host = (value, dark) => ({ localStorage: { getItem: () => value }, matchMedia: () => ({ matches: dark }) });
  for (const value of [null, "system"]) {
    assert.deepEqual(readThemeSnapshot(host(value, true)), { status: "ready", preference: "system", resolved: "dark" });
    assert.deepEqual(readThemeSnapshot(host(value, false)), { status: "ready", preference: "system", resolved: "light" });
  }
  for (const preference of ["light", "dark"]) {
    assert.deepEqual(readThemeSnapshot(host(preference, preference !== "dark")), { status: "ready", preference, resolved: preference });
  }
  assert.equal(readThemeSnapshot(host("broken", false)).status, "failed");
});

test("storage getters, reads and media errors remain explicit failures without a theme", () => {
  const failure = new Error("storage access denied");
  const deniedGetter = { get localStorage() { throw failure; } };
  const deniedRead = { localStorage: { getItem() { throw failure; } } };
  const deniedMedia = { localStorage: { getItem: () => "system" }, matchMedia() { throw failure; } };
  for (const host of [deniedGetter, deniedRead, deniedMedia]) {
    assert.deepEqual(readThemeSnapshot(host), { status: "failed", message: failure.message });
  }
});

test("a failed media subscription is reported and retry never bypasses the failure", () => {
  const events = new EventTarget();
  const snapshots = [];
  const failure = new Error("media subscription denied");
  const host = {
    localStorage: { getItem: () => "dark" },
    matchMedia() { throw failure; },
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
  };
  const unsubscribe = subscribeThemeSnapshots(host, snapshot => snapshots.push(snapshot));
  events.dispatchEvent(new Event(themeChangeEvent));
  assert.deepEqual(snapshots, [
    { status: "failed", message: failure.message },
    { status: "failed", message: failure.message },
  ]);
  unsubscribe();
  events.dispatchEvent(new Event(themeChangeEvent));
  assert.equal(snapshots.length, 2);
});

test("subscriptions observe media and storage changes and release every listener", () => {
  const events = new EventTarget();
  const media = new EventTarget();
  media.matches = false;
  let preference = "system";
  const snapshots = [];
  const host = {
    localStorage: { getItem: () => preference },
    matchMedia: () => media,
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
  };
  const unsubscribe = subscribeThemeSnapshots(host, snapshot => snapshots.push(snapshot));
  media.matches = true;
  media.dispatchEvent(new Event("change"));
  preference = "light";
  events.dispatchEvent(new Event("storage"));
  assert.deepEqual(snapshots.map(snapshot => snapshot.resolved), ["light", "dark", "light"]);
  unsubscribe();
  media.dispatchEvent(new Event("change"));
  events.dispatchEvent(new Event("storage"));
  events.dispatchEvent(new Event(themeChangeEvent));
  assert.equal(snapshots.length, 3);
});

test("saving publishes only after persistence succeeds and cannot invent a volatile preference", () => {
  const phases = [];
  const host = {
    localStorage: { setItem(key, value) { assert.equal(key, "gfx-ui-docs-theme"); phases.push(value); } },
    dispatchEvent(event) { assert.equal(event.type, themeChangeEvent); phases.push("notify"); return true; },
  };
  saveThemePreference(host, "dark");
  assert.deepEqual(phases, ["dark", "notify"]);
  const failure = new Error("quota exhausted");
  host.localStorage.setItem = () => { throw failure; };
  assert.throws(() => saveThemePreference(host, "light"), error => error === failure);
  assert.deepEqual(phases, ["dark", "notify"]);
});
