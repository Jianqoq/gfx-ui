import { cp, readFile, writeFile } from "node:fs/promises";

// Cloudflare Vite v2 emits a Build Output directory. Sites and local Wrangler
// consume dist, alongside the build IDs written there by Vinext.
const worker = new URL("../.cloudflare/output/v1/workers/default/", import.meta.url);
const dist = new URL("../dist/", import.meta.url);
const config = JSON.parse(await readFile(new URL("worker.config.json", worker), "utf8"));
const wrangler = {
  name: config.name,
  main: config.manifest.mainModule,
  compatibility_date: config.compatibilityDate,
  compatibility_flags: config.compatibilityFlags,
  no_bundle: true,
  rules: [{ type: "ESModule", globs: ["**/*.js", "**/*.mjs"] }],
  assets: { directory: "../client" },
  d1_databases: [],
  r2_buckets: [],
};

for (const [binding, resource] of Object.entries(config.env)) {
  if (resource.type === "d1") {
    wrangler.d1_databases.push({
      binding,
      database_name: resource.name,
      database_id: resource.id,
    });
  } else if (resource.type === "r2") {
    wrangler.r2_buckets.push({ binding, bucket_name: resource.name });
  } else {
    throw new Error(`Unsupported Worker binding ${binding}`);
  }
}

await cp(new URL("bundle/", worker), new URL("server/", dist), { recursive: true });
await cp(new URL("assets/", worker), new URL("client/", dist), { recursive: true });
await writeFile(new URL("server/wrangler.json", dist), JSON.stringify(wrangler, null, 2));
