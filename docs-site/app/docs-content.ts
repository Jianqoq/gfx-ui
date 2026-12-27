export type ComponentGroup =
  | "Actions"
  | "Forms"
  | "Selection"
  | "Overlays"
  | "Data display"
  | "Scrolling"
  | "Window";

export type PreviewKind =
  | "button"
  | "badge"
  | "checkbox"
  | "toggle"
  | "radio"
  | "input"
  | "select"
  | "tabs"
  | "modal"
  | "progress"
  | "slider"
  | "list"
  | "data"
  | "scroll"
  | "window"
  | "color";

export type ApiItem = {
  name: string;
  description: string;
  type: string;
  defaultValue: string;
};

export type ComponentDoc = {
  slug: string;
  label: string;
  group: ComponentGroup;
  description: string;
  module: string;
  preview: PreviewKind;
  code: string;
  apis: ApiItem[];
  accessibility: string[];
  related: string[];
};

const buttonCode = `use gfx_components::button::{
    Button, ButtonEvents, ButtonModel, ButtonPalette, ButtonStyle,
};

self.action.setup_styles(ButtonStyle::default())?;
self.action.setup_model(ButtonModel::new("Run action"))?;
self.action.setup_theme(ButtonPalette::light())?;
self.action.setup_events(
    ctx,
    ButtonEvents::new(move |_| {
        println!("Button activated");
        Ok(())
    }),
)?;

// Keep a gfx_ui::history::History in application state. Its commands own live
// labels and availability; record or execute document edits through that history.
let undo = self.history.undo_command();
self.undo.setup_model(ButtonModel::from_command(&undo))?;
self.root.register_command(ctx, &undo)?;

// Keep AsyncResource<Quote> in application state, and register
// ResourceCompletion<Quote> with AppRunner::on_message before loading.
// That handler calls app.quote.apply(completion) on the UI thread.
let quote = self.quote.clone();
let refresh = gfx_ui::command::Command::new("quote.refresh", "Refresh", move |ctx| {
    quote.load(ctx.async_executor(), |_| async { fetch_quote().await })
});
self.refresh.setup_model(ButtonModel::from_command(&refresh))?;
self.root.register_command(ctx, &refresh)?;
// Bind a retained quote.select(...) result to Text for loading/errors/data.
// reload() repeats the last factory; cancel() retains the last good value.
// EventCtx's executor is cancelled when its window closes; reopening uses a fresh scope.`;

function starter(module: string, names: string[]) {
  return `use gfx_components::${module}::{${names.join(", ")}};\n\n// Add the component to your #[component] hierarchy, then configure\n// its styles, model, theme, and events during ElementSetup.`;
}

function api(name: string, description: string, defaultValue = "—"): ApiItem {
  return { name, description, type: name, defaultValue };
}

function component(
  slug: string,
  label: string,
  group: ComponentGroup,
  description: string,
  preview: PreviewKind,
  names: string[],
  accessibility: string[],
  related: string[],
  apis = names.map((name) => api(name, `${name} configuration and behavior.`)),
): ComponentDoc {
  return {
    slug,
    label,
    group,
    description,
    module: `gfx_components::${slug.replaceAll("-", "_")}`,
    preview,
    code: starter(slug.replaceAll("-", "_"), names),
    apis,
    accessibility,
    related,
  };
}

const keyboardActivation = [
  "Tab moves focus to the control when it is enabled.",
  "Enter or Space activates the focused control.",
  "Disabled controls are removed from pointer and keyboard activation.",
];

export const components: ComponentDoc[] = [
  {
    slug: "button",
    label: "Button",
    group: "Actions",
    description: "Triggers an action or event when activated.",
    module: "gfx_components::button",
    preview: "button",
    code: buttonCode,
    apis: [
      api("ButtonStyle", "Layout and geometry configuration for the button.", "ButtonStyle::default()"),
      api("ButtonPalette", "Theme colors for idle, hover, pressed, focus, and disabled states.", "ButtonPalette::light()"),
      api("ButtonModel", "Label and reactive enabled-state binding.", "—"),
      api("ButtonModel::from_command", "Binds command labels and availability, including application History undo/redo actions."),
      api("ButtonEvents", "Activation callback and visual transition policy.", "ButtonEvents::default()"),
    ],
    accessibility: keyboardActivation,
    related: ["checkbox", "toggle", "action-menu"],
  },
  component("checkbox", "Checkbox", "Actions", "Toggles an independent boolean choice. The mark always follows the checked model; set CheckboxEvents.checked to VisualTransition::Instant to disable its motion.", "checkbox", ["Checkbox", "CheckboxStyle", "CheckboxModel", "CheckboxEvents"], keyboardActivation, ["toggle", "radio"]),
  component("toggle", "Toggle", "Actions", "Switches a persistent setting on or off. Compatible brushes animate continuously; different brush kinds switch at the transition endpoint. Invalid reactive paint reports a frame error until corrected.", "toggle", ["Toggle", "ToggleStyle", "ToggleModel", "ToggleEvents"], keyboardActivation, ["checkbox", "radio"]),
  component("radio", "Radio", "Actions", "Selects one value from a mutually exclusive group.", "radio", ["Radio", "RadioStyle", "RadioModel", "RadioEvents"], ["Arrow keys should move between choices in a logical group.", ...keyboardActivation.slice(0, 2)], ["checkbox", "select"]),
  component("action-menu", "Action Menu", "Actions", "Presents a compact list of commands from a trigger.", "list", ["ActionMenu", "ActionMenuStyle", "ActionMenuEvents", "ActionMenuController"], ["Arrow keys move through enabled menu items.", "Enter activates the highlighted command.", "Escape dismisses the menu and restores focus."], ["dropdown", "popover"]),
  component("badge", "Badge", "Actions", "Adds a short status or count beside another element.", "badge", ["Badge"], ["Status text must remain available to assistive technology.", "Do not rely on color alone to communicate state."], ["button", "progress-bar"]),

  component("input", "Input", "Forms", "Captures and validates editable text.", "input", ["Input", "InputEventArgs", "InputChangeHandler", "InputSubmitHandler"], ["The accessible name should describe the expected value.", "Tab focuses the field; standard editing keys remain available.", "Validation errors should be exposed as text, not color alone."], ["combo-box", "select"]),
  component("select", "Select", "Forms", "Chooses one value from a finite list.", "select", ["Select", "SelectStyle", "SelectModel", "SelectEvents", "SelectController"], ["Enter or Space opens the list.", "Arrow keys change the highlighted option.", "Escape closes the list without changing focus."], ["combo-box", "list-box"]),
  component("combo-box", "ComboBox", "Forms", "Filters a choice list with editable text.", "input", ["ComboBox", "ComboBoxStyle", "ComboBoxModel", "ComboBoxEvents", "ComboBoxController"], ["The text field and popup list expose one combined control.", "Arrow keys navigate filtered results.", "Escape closes the popup while preserving the typed value."], ["input", "select"]),
  component("dropdown", "Dropdown", "Forms", "Anchors arbitrary selectable content to a trigger, preserving fractional layout coordinates. Positioning requires committed trigger geometry; height caps must be finite and nonnegative.", "select", ["Dropdown", "DropdownStyleArgs", "DropdownEventArgs"], ["Focus moves into the popup when it opens.", "Escape closes the popup and restores trigger focus."], ["dyn-dropdown", "popover"]),
  component("dyn-dropdown", "DynDropdown", "Forms", "Builds dropdown rows dynamically from runtime data with validated height caps and one measured panel viewport.", "select", ["DynDropdown", "DynDropdownStyleArgs", "DynDropdownEventArgs"], ["Dynamic rows preserve a stable semantic order.", "Escape closes the popup and restores trigger focus."], ["dropdown", "virtual-list-box"]),
  component("color-picker", "Color Picker", "Forms", "Edits a color through visual and numeric controls.", "color", ["ColorPicker"], ["Numeric channels remain keyboard editable.", "Current color should have a text equivalent.", "Focus order follows the visible editing controls."], ["input", "slider"]),

  component("tabs", "Tabs", "Selection", "Switches between related content views.", "tabs", ["Tabs", "TabsItems"], ["The active tab exposes selected state.", "Arrow keys move between tabs.", "Tab moves focus into the active panel."], ["select", "radio"]),
  component("list-box", "ListBox", "Selection", "Selects one or more rows from a visible list.", "list", ["ListBox", "ListBoxStyle", "ListBoxModel", "ListBoxEvents", "ListBoxSelectionMode"], ["Arrow keys move the active row.", "Selection state is exposed independently from focus.", "Typeahead jumps to matching labels."], ["select", "virtual-list-box"]),
  component("virtual-list-box", "VirtualListBox", "Selection", "Combines list selection with row virtualization.", "list", ["VirtualListBox", "VirtualListBoxModel", "VirtualListBoxEvents", "VirtualListBoxData"], ["Logical item count remains available when rows are virtualized.", "Automation can scroll directly to a logical index.", "Selection survives row recycling."], ["list-box", "virtual-list"]),

  component("modal", "Modal", "Overlays", "Places blocking content above the current window.", "modal", ["Modal", "ModalStyle", "ModalEvents", "ModalController"], ["Focus is contained while the modal is open.", "Escape may dismiss when the product permits it.", "Focus returns to the invoking control on close."], ["popover", "tooltip"]),
  component("popover", "Popover", "Overlays", "Positions dismissible content beside a trigger.", "modal", ["Popover", "PopoverEventArgs", "PopoverController", "PopoverPlacement", "PopoverStyleArgs"], ["The trigger exposes expanded state.", "Escape closes the popover.", "Dismissal restores focus to a predictable location."], ["dropdown", "tooltip"], [
    api("PopoverStyleArgs", "Chooses placement, a finite nonnegative gap, and finite nonnegative viewport padding."),
    api("PopoverController::open_at", "Returns Result. Rejects invalid window coordinates before changing the active anchor."),
    api("Popover::setup_popover_styles", "Returns Result. Invalid configuration leaves the accepted style unchanged."),
  ]),
  component("tooltip", "Tooltip", "Overlays", "Shows concise supporting text for a hovered or focused target.", "modal", ["Tooltip", "TooltipController"], ["Tooltip content appears for keyboard focus as well as hover.", "The target remains the keyboard focus owner.", "Essential instructions should not exist only in a tooltip."], ["popover", "button"], [
    api("TooltipStyleArgs", "Configures validated placement, padding, size limits, tail geometry and motion."),
    api("TooltipController::show_at", "Reveals at a finite window coordinate and returns placement errors."),
    api("TooltipController::reanchor_at", "Returns Result<bool>. False means closed; invalid input preserves the accepted placement. It never reveals a closed tooltip."),
  ]),

  component("progress-bar", "Progress Bar", "Data display", "Communicates completion for a bounded task. Finite progress clips to the unit interval; nonfinite updates report an error until corrected.", "progress", ["ProgressBar", "ProgressBarStyle", "ProgressBarModel", "ProgressBarTheme"], ["Expose the current value, minimum, and maximum.", "Provide visible text when exact progress matters."], ["slider", "badge"], [
    api("ProgressBar::set_value", "Returns Result. Invalid values preserve the bound source; an accepted imperative value detaches it."),
    api("ProgressBar::thickness / corner_radius", "Return Result and reject nonfinite or negative geometry before changing the component."),
  ]),
  component("data-grid", "DataGrid", "Data display", "Virtualizes sortable rows and horizontally scrolling columns, with incremental keyed row-height caches.", "data", ["DataGrid", "DataGridStyle", "DataGridModel", "DataGridEvents", "DataGridColumn", "DataGridRowHeightPolicy"], ["Headers expose sort direction.", "Frozen columns remain in the logical row order.", "Virtualization preserves logical row and column counts."], ["virtual-list", "tree-view"], [
    api("DataGrid::setup_model", "Replaces source, selection and sort bindings; mounted consumers follow before the next layout. Omitted optional sources start fresh. Columns and their visual order are preserved."),
    api("DataGridModel::row_height_by", "Caches pure item-derived heights. Keyed updates resolve changed rows; sorting reuses cached heights."),
    api("DataGridModel::measured_row_height", "Measures resident content and preserves unaffected keyed offscreen heights. Model binding rejects nonfinite estimates or estimates below one logical pixel."),
    api("DataGrid::invalidate_rows", "Rebinds pooled rows and clears height caches after external presentation inputs change."),
    api("DataGrid::watch_invalidate", "Tracks an external DerivedCell presentation dependency and invalidates rows and heights when it changes."),
    api("DataGridColumn", "Column identity, width, formatting, sorting and cell editing configuration."),
    api("DataGridStyle", "Grid geometry and fixed-height defaults."),
  ]),
  component("tree-view", "TreeView", "Data display", "Displays expandable hierarchical data.", "data", ["TreeView", "TreeViewItems", "TreeNode", "TreeGuideStyle"], ["Left and Right collapse and expand branches.", "Arrow keys move through visible tree items.", "Each node exposes its level and expanded state."], ["list-box", "data-grid"]),
  component("virtual-tree-view", "VirtualTreeView", "Data display", "Virtualizes large hierarchical data and updates only the affected visible subtree.", "data", ["VirtualTreeView", "VirtualTreeViewItems", "VirtualTreeViewController", "VirtualTreeRevealAlignment", "TreeNode", "TreeRowMeta"], ["Left and Right collapse and expand branches.", "Focus follows stable node identity through expansion and source replacement.", "Only viewport rows are materialized."], ["tree-view", "virtual-list", "scroll-area"], [
    api("VirtualTreeView::items", "Binds a retained tree and rejects duplicate IDs, including collapsed descendants. Returns Result; use items(...)?.bind_row(...). Removed views reject new bindings and retire source observers."),
    api("VirtualTreeView::attach_scroll_area", "Returns Result. Connects the owning ScrollArea viewport and offsets, rejecting a mismatched content owner or removed view."),
    api("VirtualTreeView::controller", "Reveals a node, expands its ancestors, and supports start, center, end, or nearest alignment. reveal_node returns Result<bool>; actual node removal makes a retained controller return false."),
    api("VirtualTreeView::watch_invalidate", "Returns Result. Rebinds visible rows when an external presentation dependency changes; removed views reject new subscriptions."),
  ]),

  component("scroll-area", "ScrollArea", "Scrolling", "Adds controlled scrolling and configurable scroll bars.", "scroll", ["ScrollArea", "ScrollAreaStyle", "ScrollAreaController", "ScrollAxes", "ScrollBarPlacement"], ["Wheel and touchpad input follow the enabled axes.", "Keyboard focus remains on the contained control.", "Ensure-visible uses the same controller path as user scrolling."], ["virtual-list", "data-grid"], [
    api("ScrollAreaController::viewport", "Returns Option<ScrollViewport>: None before the first layout, then Some for the committed viewport, including zero width or height."),
    api("ScrollAreaController::scroll_to", "Returns Result. Moves right/down by positive offsets and rejects nonfinite coordinates before moving either axis."),
    api("ScrollAreaController::scroll_by", "Returns Result with the actual clamped movement. Invalid deltas leave both axes unchanged."),
    api("ScrollAreaController::ensure_visible", "Returns Result<bool> with whether the offset changed. Repeating a reveal succeeds without movement; oversized targets receive maximum possible exposure. Invalid target or viewport geometry reports an error."),
    api("ScrollArea::scrollbar_width", "Authors a finite nonnegative width, validated during layout instead of replacing invalid input with zero."),
    api("ScrollArea::scroll_bar_style", "Returns Result. Requires finite nonnegative dimensions and resting <= hover <= hit thickness before changing either scrollbar axis."),
    api("ScrollArea::setup_styles", "Rejects invalid scrollbar geometry before changing axes, placement, or the accepted style."),
    api("ScrollArea::bind_horizontal_metrics_inset", "Binds a frozen-column inset. Invalid reactive extents report a layout error; finite insets clip the available horizontal viewport."),
  ]),
  component("virtual-list", "VirtualList", "Scrolling", "Materializes only visible rows for large collections.", "scroll", ["VirtualList", "VirtualListItems", "VirtualListRowBinding"], ["Logical item count is independent of materialized rows.", "Focused rows remain stable while the viewport changes.", "Automation can address logical indexes."], ["scroll-area", "virtual-list-box"], [
    api("VirtualList::attach_scroll_area", "Returns Result. Attach the owning ScrollArea before layout, event setup or reorder setup. Unpublished and zero-size viewports materialize no rows."),
    api("VirtualList::items", "Returns Result; use items(...)?.bind_row(...). Source subscriptions retire on node removal and destruction, while event-only teardown preserves them."),
    api("VirtualList::item_height", "Returns Result. The fixed O(1) path requires a finite height of at least one logical pixel."),
    api("VirtualList::measured_item_height", "Returns Result. Resident rows measure intrinsically; offscreen rows use a validated estimate and corrections settle before presentation."),
    api("VirtualList::item_width", "Returns Result. Sets a finite nonnegative uniform row width; explicit zero remains zero."),
    api("VirtualList::bind_item_width", "Returns Result. Binds both row width and horizontal extent. Invalid later samples fail frame preparation until corrected."),
    api("VirtualList::bind_content_width", "Returns Result. Binds only the horizontal extent while pooled rows remain viewport-wide and position their own columns."),
    api("VirtualListRowBinding::map", "Derives presentation from the current logical row index. Removed rows publish None permanently, even when an application retains the output."),
  ]),

  component("slider", "Slider", "Forms", "Adjusts a numeric value across a bounded range.", "slider", ["Slider", "SliderStyle", "SliderModel", "SliderEvents"], ["Arrow keys change the value by its finite nonnegative step.", "Semantics and thumb position share the last accepted normalized value.", "The thumb remains focus-visible during keyboard input."], ["progress-bar", "input"], [
    api("Slider::set_value", "Returns Result. Finite values clip to 0..=1; nonfinite values fail before changing the current model."),
    api("Slider::apply_style", "Returns Result. Rejects nonfinite or negative thumb/track sizes and clears omitted old shadow configuration."),
    api("Slider::value_state", "Returns an owned handle to the current model source. A nonfinite reactive write rejects the frame until recovery or removal."),
    api("Slider::setup_model", "Replaces value and availability sources; existing input handlers follow the new model and stop after node removal."),
  ]),
  component("window-title-bar", "Window Title Bar", "Window", "Builds a custom native title bar with window controls.", "window", ["WindowTitleBar", "WindowTitleBarStyle", "WindowTitleBarPalette", "WindowTitleBarModel", "WindowTitleBarEvents"], ["Minimize, maximize, and close have accessible names.", "The draggable region excludes interactive controls.", "Native keyboard and snap behavior remain available."], ["button", "popover"]),
];

export const groups: ComponentGroup[] = [
  "Actions",
  "Forms",
  "Selection",
  "Overlays",
  "Data display",
  "Scrolling",
  "Window",
];

export function findComponent(slug: string): ComponentDoc {
  const component = components.find((item) => item.slug === slug);
  if (!component) throw new RangeError(`Unknown component: ${slug}`);
  return component;
}

/** The component belongs to the address, leaving the fragment for ordinary page anchors. */
export function componentUrl(base: URL, slug: string): URL {
  const url = new URL(base);
  url.searchParams.set("component", slug);
  url.hash = "";
  return url;
}

export function componentFromUrl(url: URL): ComponentDoc {
  // An absent selector opens the authored landing page; a present invalid selector is an error.
  const slug = url.searchParams.get("component");
  return findComponent(slug === null ? "button" : slug);
}

export function apiAnchorId(name: string): string {
  return `api-${name.toLowerCase().replace(/[^a-z0-9_-]/g, "-")}`;
}
