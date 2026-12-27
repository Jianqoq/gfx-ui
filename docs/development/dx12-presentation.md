# Native DX12 presentation

Native window creation requires the actual per-monitor V2 thread policy. Two first-window threads
can both observe an unset process policy before one installs it. Win32 then rejects the other's
setter with access denied because process policy can be set once. Creation rechecks the actual
thread policy after a setter failure and accepts the already-correct V2 postcondition; incompatible
embedding/thread policies remain errors. A fresh-process, post-read barrier regression exercises
both threads against real Win32 calls. This fixes the initialization race rather than retrying window
creation. See [SetProcessDpiAwarenessContext](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setprocessdpiawarenesscontext).

The DX12 host attaches a composition swapchain to a DirectComposition visual tree on the existing
top-level HWND. The HWND uses `WS_EX_NOREDIRECTIONBITMAP`; it has no child presenter, second layout,
or independent window-size state. This replaces HWND swapchain presentation, where profiling found
`WAS_STILL_DRAWING` rejecting fully rendered resize frames and causing repeated UI/render work.

## Test process startup

DX12 unit tests enable D3D12 validation before the first device. They also initialize DXGI
debugging once, before any host can create a device or composition swapchain. D3D12 validation
alone left DXGI debug state uninitialized until concurrent swapchain creation. A crash dump
showed a null debug interface in `CDXGISwapChain::InitializeSwapChainState`.

Create and release a temporary factory with
[`DXGI_CREATE_FACTORY_DEBUG`](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-createdxgifactory2)
inside the startup barrier. Propagate initialization errors to all callers. Each host still
creates its own factory with the normal flags. Device creation, presentation and teardown can
proceed concurrently. Application builds skip the test startup barrier.

## Pixel mapping and capacity

The foreground swapchain uses the composition API's required flip-sequential/STRETCH descriptor.
Its source rectangle remains the full allocation and its matrix and visual transforms stay identity.
The HWND clips those natural pixel bounds. Shrinking the DXGI source rectangle with `SetSourceSize`
is prohibited: the rejected experiment stretched fixed text despite a NONE HWND scaling descriptor.

Swapchain and render-target capacity grow geometrically and release greater-than-threefold excess.
Only capacity changes retire frame slots and call `ResizeBuffers`. Logical viewport changes reuse
the allocations and report zero configuration/retirement work. Each copy clears all foreground
capacity to the opaque theme background before copying the exact logical viewport.

## Exposed-area background

A foreground texture cannot cover client pixels beyond its current capacity while its replacement
frame is pending. A separate solid background visual covers every supported viewport, behind the
foreground. It scales one uniform texel to the DX12 maximum texture dimension; this scales only a
solid color, never scene content, and does not allocate a display-sized texture.

The background's fixed two-buffer, one-texel swapchain is an internal color resource. Presentation
buffer-count preferences configure the main foreground swapchain. Both use the same device and
queue. The normal frame copy command list clears a background buffer only after its desired RGB
color differs from the last accepted background presentation. Unchanged colors require no extra
clear or Present. The foreground's spare pixels use the same opaque RGB value. Alpha is ignored.

Both Present calls remain nonblocking. An unsuccessful background Present leaves the color pending;
only an accepted one updates its cache. A frame acknowledges UI work only when its foreground and
required background presentation succeeded. Either surface's fatal error propagates. The host
fence is signaled after both Present calls and covers their preceding copies/clears. Failed fence
confirmation retains the full composition tree and both swapchains with the existing GPU ownership
chain. The background never resizes, and foreground resizing still releases completed copy-list
references before `ResizeBuffers`.

`EventCtx::bind_native_resize_background` supplies the opaque application theme color through weak
window storage. Scene painting remains the renderer's responsibility. The composition graph is
committed once during creation; ordinary resize does not rebuild or recommit the graph.

## Verification

The parallel factory regression runs in a fresh process so other tests cannot preload
`DXGIDebug.dll`. Both threads must observe the module before any device is created.

```powershell
cargo test --release --features dx12 --lib concurrent_first_factories_load_dxgi_debug_before_device_creation
```

Run normal GPU acceptance, capacity, pipeline-bound and copy-readback tests in release mode. The
matrix/source-size regression checks that source capacity and identity mapping survive resize.

The following additional regression requires an interactive desktop; it creates a small topmost,
non-activating test window and reads actual composed pixels, rather than GPU-only readback:

```powershell
cargo test --release -p gfx_ui --no-default-features --features dx12 --lib enlarged_window_before_next_frame -- --ignored --test-threads=1
```

It keeps an old foreground frame while doubling the HWND size beyond capacity, verifies unchanged
marker pixels and the exposed background, switches the background color, and minimizes/restores.
It exercises Auto, VSync and supported Immediate presentation using the production render/present
path. Native show/restore animations are disabled only on this test HWND. The test first failed on
the exposed-area pixel without the background visual.

For performance, use the application's real native Replay chart resize harness with compiler
monitoring and alternating DX12/Vulkan runs. Separate screenshots from timing measurements. Count
accepted presentation intervals as application progress, not physical scanout FPS. Confirm both
light/dark fixed-anchor pixels, exposed-area colors, actual HWND motion and titlebar dragging.
