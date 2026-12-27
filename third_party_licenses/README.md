# Licensing and distribution

Original workspace code is available under [MIT](../LICENSE-MIT) or
[Apache-2.0](../LICENSE-APACHE) at the recipient's choice. Third-party material retains
its original terms. The project license does not grant rights to third-party assets.

## Native applications

For a release using the standard gfx_ui backends, ship the project license files and
[THIRD_PARTY_NOTICES.txt](../THIRD_PARTY_NOTICES.txt) with the application, for example
in a readable licenses directory. The application packager handles this step.
Keep any applicable change notices and add the application's own dependencies and assets.
Recheck the final package if it bundles external tools, SDK components or additional fonts.

Run these commands from the workspace root with Python 3.10 or later. Cargo needs the
locked sources in its cache. Use `cargo fetch --locked` to populate an empty cache.

~~~sh
python -m doctest third_party_licenses/generate.py
python -m unittest third_party_licenses.test_generate
python third_party_licenses/generate.py --check
cargo package --list --allow-dirty --locked -p gfx_ui
cargo package --list --allow-dirty --locked -p macros
~~~

After a dependency or notice change, run `python third_party_licenses/generate.py`,
review the output and repeat the checks. Cargo archives individual workspace members
without files above their package roots. The generator therefore also writes a combined
`LICENSE` inside each child crate. Keep generated files in version control.

The inventory combines ordinary Cargo dependencies for Windows x64 DX12 and Vulkan,
and for Apple silicon and Intel macOS Metal. It excludes build-only, proc-macro and
test dependencies. Review additional targets, copied generated code and redistributed
build tools separately. It selects Apache-2.0 for packages offering that option, except
for tileink and cosmic-text where it includes the MIT notices. The enabled `std`
feature determines [dpi's license](https://docs.rs/dpi/0.1.2/dpi/).

## Notices embedded in dependencies

The package license alone missed credits in upstream source files. The generator now
extracts these additional notices from the locked Cargo sources for all standard backends.
When upgrading a crate listed in `SOURCE_NOTICES`, review the upstream files, update the
version and extraction rule, then check the regenerated text and tests. A matching
`--check` confirms reproducibility. New dependencies still need a source review.

- [image](https://github.com/image-rs/image/blob/76e57184f22772dad1138e96954e57945406b15e/src/codecs/jpeg/transform.rs)
  ports the Independent JPEG Group's forward DCT. Keep the IJG acknowledgement with
  executables that include the encoder. If redistributing that source, also provide the
  original IJG README and identify changes as required by its terms.
- [color_quant](https://github.com/image-rs/color_quant/blob/6c302d2d1540496584476d513dd75b815f14e7a1/src/lib.rs)
  retains the Piston and Anthony Dekker notices for NeuQuant.
- [tiny-skia-path](https://github.com/linebender/tiny-skia/tree/e48b9027762d33731e60e40eb17eaa4f583b0185/path/src)
  has additional source copyrights under its BSD terms, including the Android Open Source Project.
- [cursor-icon](https://github.com/rust-windowing/cursor-icon/blob/766287581de8b4895d018c2d15ada77627a954f0/src/lib.rs)
  includes cursor names and descriptions from CSS UI Level 3. Keep the W3C license,
  short notice and attribution accessible when redistributing that material.
- [glam](https://github.com/bitshifter/glam-rs/blob/8b4cf297ae39396e9ff96b7205bc01878ad3e6f1/ATTRIBUTION.md)
  includes MIT notices for DirectXMath, Realtime Math and GLM.

## Reviewed sources

- [Flutter](flutter-hit-test.txt) informed the hit entry and path design in
  [result.rs](../src/hit_test/result.rs). The Rust implementation stores a leaf-to-root
  path of hit entries. The notice credits the design reference.
- [Chromium](chromium-styled-stroke.txt) supplied the stroke fitting and border
  references for [dashed borders](../src/elements/rect/border.rs).
- The locked gfx_motion checkout records the Motion port in `upstream.json`.
  The generator includes its `LICENSE-MOTION` and the [Unicode notice](https://www.unicode.org/license.txt)
  for data such as the HarfRust emoji tables. It also includes package-level NOTICE,
  COPYRIGHT and PATENTS files when present.
- Some registry archives omit license texts. The versioned supplements come from
  [Taffy](https://github.com/DioxusLabs/taffy/blob/eb6450694f33e2b7413e40677f230ff63f0fc194/LICENSE),
  [HarfRust](https://github.com/harfbuzz/harfrust/blob/efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca/LICENSE),
  [clipboard-win](https://github.com/DoumanAsh/clipboard-win/blob/3b27cf2bfd1adcfa6e0264eb51c1025ddaf0f342/LICENSE)
  and [objc2](https://github.com/madsmtm/objc2/blob/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt).
  The [later objc2 license notes](https://github.com/madsmtm/objc2/blob/8852b424193ca41602281b3d7540d7c8ed51e49a/LICENSE.md)
  identify the MIT components and discuss the separate Apple SDK terms.
- [Inter.ttf](../tests/fonts/Inter.ttf) is the Google Fonts
  [Inter variable font](https://github.com/google/fonts/tree/main/ofl/inter),
  Git blob `047c92f6e2212473dc436020afed689527076d44`. Keep its
  [OFL](../tests/fonts/OFL-Inter.txt) with the test fixture. Devtools uses system fonts.

## Documentation site

The footer links to [licenses.txt](../docs-site/public/licenses.txt). Run `npm test`
in `docs-site` to compare that file against Vite's client, server and SSR inventories.
Review and update the file when versions or license texts change. The site includes
the upstream [plugin-rsc license](https://github.com/vitejs/vite-plugin-react/blob/plugin-rsc%400.5.26/LICENSE),
embedded [PrismJS](https://github.com/PrismJS/prism/blob/v1.29.0/LICENSE), generated
CSS and runtime credits, and the [Geist](https://github.com/google/fonts/blob/main/ofl/geist/OFL.txt)
and [Geist Mono](https://github.com/google/fonts/blob/main/ofl/geistmono/OFL.txt) notices.
If shipping `node_modules` or a container with native Sharp binaries, review its
platform-specific licenses and source obligations separately.
