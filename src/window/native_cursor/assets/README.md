# Original hand cursors

`grab.svg` and `grabbing.svg` are the editable sources for the original hand cursors.
They were drawn for gfx_ui; no Chromium, Mozilla or other third-party cursor assets are included.
Both use a 32 × 32 canvas, ivory fill, charcoal outline and a shared hand-center hotspot at (16, 19).

`grab.cur` and `grabbing.cur` contain 32, 48, 64, 96, 128 and 256 pixel frames with 32-bit alpha.
Each frame is rasterized directly from its SVG, preserving smooth edges at its native size.
Windows owns cursor movement; these assets do not add chart paint work.

To regenerate, make the `sharp` Node.js package available (locally or through `NODE_PATH`), then run:

```sh
node src/window/native_cursor/assets/generate.cjs
```

Commit the SVG sources and generated CUR files together. Node and sharp are development-only
export tools; neither is needed to build or run gfx_ui. The original black/white character masks
were removed because they could not preserve the approved design's antialiased contours.

Grab retains the approved original silhouette and finger separations; only its inner palm
crease is removed, so it reads as the back of a right hand. This fixes the artwork itself;
neither the exporter nor the native loader mirrors or reshapes it. Grabbing is unchanged.
Both states keep the shared hotspot and antialiased outlines.
