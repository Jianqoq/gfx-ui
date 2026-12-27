import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { unstable_dev } from "wrangler";

test("server-renders the component archive with navigation and themes", async (t) => {
  // The production bundle imports cloudflare:workers. Run the built entry in
  // the local Workers runtime so its platform imports and assets are exercised.
  const worker = await unstable_dev("dist/server/index.js", {
    config: "dist/server/wrangler.json",
    local: true,
    ip: "127.0.0.1",
    port: 0,
    persist: false,
    logLevel: "error",
    experimental: { disableDevRegistry: true, watch: false },
  });
  t.after(() => worker.stop());
  const response = await worker.fetch("/", { headers: { accept: "text/html" } });
  assert.equal(response.status, 200);
  assert.match(response.headers.get("content-type") ?? "", /^text\/html\b/i);

  const html = await response.text();
  assert.match(html, /<title>gfx_ui Components Archive/);
  assert.match(html, />Components</);
  assert.ok(html.includes('href="https://github.com/Jianqoq/gfx-ui"'));
  assert.ok(html.includes("Archived examples for <code>gfx_components</code>"));
  assert.ok(html.includes("<code>gfx_ui_shadcn</code>"));
  for (const label of ["Button", "Checkbox", "Input", "Select", "Tabs", "Modal", "DataGrid", "TreeView", "ScrollArea", "VirtualList", "Window Title Bar"]) {
    assert.ok(html.includes(">" + label + "</button>"), "Missing navigation entry " + label);
  }
  for (const theme of ["Light", "Dark", "System"]) {
    assert.ok(html.includes('aria-label="' + theme + ' theme"'), "Missing theme control " + theme);
  }
  assert.match(html, /Live preview/);
  assert.match(html, /ButtonStyle/);
  assert.match(html, /gfx-ui-docs-theme/);
  assert.match(html, /href="\/licenses\.txt"/);

  const licenses = await worker.fetch("/licenses.txt");
  assert.equal(licenses.status, 200);
  assert.equal(await licenses.text(), await readFile(new URL("../public/licenses.txt", import.meta.url), "utf8"));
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
      if (!text && id === "@vitejs/plugin-rsc@0.5.41") {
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
