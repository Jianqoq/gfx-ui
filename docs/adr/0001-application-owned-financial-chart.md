# Keep Financial Chart rendering-focused and application-owned

The public Financial Chart consumes atomic UTC `ChartDataWindow` values and emits typed window and
interaction events, while its host owns asynchronous loading, Symbol Title, Shape persistence,
toolbars, localization, authoritative numeric values, and empty/loading/error content mounted in
the generic overlay slot. This boundary was chosen over an
all-in-one trading chart because `gfx_components` must remain reusable across applications and must
not couple rendering to one broker, data source, executor, time-zone preference, or product shell.

## Consequences

Series, Chart Shapes, and Trade Records remain separate public layers with separate interaction
semantics. Hosts must project their authoritative data into the chart model and resolve lazy-window
requests, but can replace storage, loading, and product UI without changing the renderer.
