import assert from "node:assert/strict";
import test from "node:test";
import { apiAnchorId, componentUrl, componentFromUrl, components, findComponent } from "../app/docs-content.ts";
import { navigateComponent } from "../app/docs-navigation.ts";

test("home navigation commits the Button route before changing selection and scrolling", () => {
  const phases = [];
  let selected = findComponent("data-grid");
  const host = {
    location: { href: "https://docs.example/?component=data-grid&campaign=retained#api" },
    history: { pushState(_state, _title, url) {
      assert.equal(selected.slug, "data-grid");
      const next = new URL(url);
      assert.equal(componentFromUrl(next).slug, "button");
      assert.equal(next.hash, "");
      assert.equal(next.searchParams.get("campaign"), "retained");
      phases.push("route");
    } },
    scrollTo(options) { assert.deepEqual(options, { top: 0, behavior: "smooth" }); phases.push("scroll"); },
  };
  navigateComponent("button", host, component => { selected = component; phases.push("selection"); });
  assert.equal(selected.slug, "button");
  assert.deepEqual(phases, ["route", "selection", "scroll"]);
});

test("invalid routes and failed history writes cannot publish a different selection", () => {
  const failure = new Error("history refused navigation");
  let writes = 0;
  let selections = 0;
  let scrolls = 0;
  const host = {
    location: { href: "https://docs.example/?component=data-grid#api" },
    history: { pushState() { writes++; throw failure; } },
    scrollTo() { scrolls++; },
  };
  const select = () => { selections++; };
  assert.throws(() => navigateComponent("missing-component", host, select), /Unknown component/);
  assert.equal(writes, 0);
  assert.throws(() => navigateComponent("button", host, select), error => error === failure);
  assert.equal(writes, 1);
  assert.equal(selections, 0);
  assert.equal(scrolls, 0);
});

test("section and API links preserve the selected component", () => {
  for (const fragment of ["#overview", "#live-preview", "#example", "#api", "#accessibility", "#api-datagridstyle"]) {
    assert.equal(componentFromUrl(new URL(`https://docs.example/?component=data-grid${fragment}`)).slug, "data-grid");
  }
});

test("history restores the component even when its previous address was a section link", () => {
  const previous = componentUrl(new URL("https://docs.example/"), "data-grid");
  previous.hash = "api";
  const next = componentUrl(previous, "button");
  assert.equal(next.hash, "");
  assert.equal(componentFromUrl(next).slug, "button");
  assert.equal(componentFromUrl(previous).slug, "data-grid");
  assert.equal(previous.hash, "#api");
});

test("component addresses round trip and unknown components are errors", () => {
  for (const component of components) {
    const url = componentUrl(new URL("https://docs.example/?campaign=retained"), component.slug);
    assert.equal(componentFromUrl(url), component);
    assert.equal(url.searchParams.get("campaign"), "retained");
    for (const related of component.related) assert.equal(findComponent(related).slug, related);
    const ids = component.apis.map((item) => apiAnchorId(item.name));
    assert.equal(new Set(ids).size, ids.length, `${component.slug} has duplicate API anchors`);
    assert.ok(ids.every((id) => !/\s/.test(id)));
  }
  assert.throws(() => findComponent("missing-component"), /Unknown component/);
  assert.throws(() => componentFromUrl(new URL("https://docs.example/?component=missing-component")), /Unknown component/);
  assert.throws(() => componentFromUrl(componentUrl(new URL("https://docs.example/"), "missing-component")), /Unknown component/);
  assert.equal(componentFromUrl(new URL("https://docs.example/#api")).slug, "button");
});
