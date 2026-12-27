import assert from "node:assert/strict";
import { access, readFile } from "node:fs/promises";
import test from "node:test";

async function render() {
  const workerUrl = new URL("../dist/server/index.js", import.meta.url);
  workerUrl.searchParams.set("test", `${process.pid}-${Date.now()}`);
  const { default: worker } = await import(workerUrl.href);
  return worker.fetch(
    new Request("http://localhost/", { headers: { accept: "text/html" } }),
    { ASSETS: { fetch: async () => new Response("Not found", { status: 404 }) } },
    { waitUntil() {}, passThroughOnException() {} },
  );
}

test("server-renders the Components reference", async () => {
  const response = await render();
  assert.equal(response.status, 200);
  assert.match(response.headers.get("content-type") ?? "", /^text\/html\b/i);

  const html = await response.text();
  assert.match(html, /<title>gfx_ui Components/);
  assert.match(html, />Components</);
  assert.match(html, />Button</);
  assert.match(html, /Live preview/);
  assert.match(html, /ButtonStyle/);
  assert.match(html, /gfx-ui-docs-theme/);
  assert.match(html, /href="\/licenses\.txt"/);
  assert.doesNotMatch(html, /Build native UI at GPU speed|Core concepts|Quick start/);
});

test("publishes font and bundled code notices with the client", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const normalize = (text) => text.replace(/\s+/g, " ").trim();
  const notices = normalize(await readFile(new URL("client/licenses.txt", dist), "utf8"));
  for (const target of ["client", "server", "server/ssr"]) {
    const file = new URL(`${target}/.vite/bundled-licenses.json`, dist);
    const entries = JSON.parse(await readFile(file, "utf8"));
    assert.ok(entries.length > 0, `Empty Vite license list for ${target}`);
    for (const { name, version, text } of entries) {
      const id = `${name}@${version}`;
      assert.ok(notices.includes(id), `Review the license for ${id}`);
      // The published plugin omits its repository's MIT file.
      if (!text && id === "@vitejs/plugin-rsc@0.5.26") {
        assert.ok(notices.includes("Yuxi (Evan) You and Vite contributors"));
      } else {
        assert.ok(text && notices.includes(normalize(text)), `Missing license text for ${id}`);
      }
    }
  }
  // Fonts, CSS and code vendored inside another package are invisible to Vite's module list.
  for (const credit of ["Geist and Geist Mono", "SIL OPEN FONT LICENSE", "Lea Verou", "Tailwind Labs", "VoidZero"]) {
    assert.ok(notices.includes(credit), `Missing attribution for ${credit}`);
  }
});

test("ships a complete component catalog and persistent theme controls", async () => {
  const [content, app, css, layout, packageJson] = await Promise.all([
    readFile(new URL("../app/docs-content.ts", import.meta.url), "utf8"),
    readFile(new URL("../app/DocsApp.tsx", import.meta.url), "utf8"),
    readFile(new URL("../app/globals.css", import.meta.url), "utf8"),
    readFile(new URL("../app/layout.tsx", import.meta.url), "utf8"),
    readFile(new URL("../package.json", import.meta.url), "utf8"),
  ]);

  for (const component of ["Button", "Checkbox", "Input", "Select", "Tabs", "Modal", "DataGrid", "TreeView", "ScrollArea", "VirtualList", "Window Title Bar"]) {
    assert.match(content, new RegExp(`\\b${component.replace(" ", "\\s+")}\\b`));
  }
  assert.match(app, /navigator\.clipboard\.writeText/);
  assert.match(app, /SearchDialog/);
  assert.match(app, /ThemeSwitcher/);
  assert.match(layout, /gfx-ui-docs-theme/);
  assert.match(css, /\[data-theme="dark"\]/);
  assert.match(css, /prefers-reduced-motion/);
  assert.match(packageJson, /@phosphor-icons\/react/);
  assert.match(packageJson, /prism-react-renderer/);
  assert.doesNotMatch(content, /Start here|Core concepts|Reference/);
  await assert.rejects(access(new URL("../app/code-samples.ts", import.meta.url)));
});
