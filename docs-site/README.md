# gfx_ui Components Archive

This site preserves interactive previews, Rust examples and API notes for the retired
`gfx_components` crate. The current standalone `gfx_ui_shadcn` library has a different API.
Keep the original imports in archived examples so they identify the correct library.

## Development

```bash
npm ci
npm run dev
```

## Validation

```bash
npm audit
npm test
npm run lint
npx tsc --noEmit
```

The production bundle imports `cloudflare:workers`. The HTML test uses Wrangler's
local runtime on loopback to exercise the built worker and serve the license file.
It does not deploy the site.

The lockfile update addresses advisories in the site dependencies. Satori 0.33.5
pins a vulnerable version of `fflate`. The scoped override selects its patched
0.7.5 release until Satori updates that pin. Check `npm audit` and the bundled
licenses after changing dependencies.
