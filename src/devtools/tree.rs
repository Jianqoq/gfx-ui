use super::{DevtoolsSelection, DevtoolsSource, layout_snapshot::computed_style};
use crate::{
    build::{Widget, WidgetTraceCollect},
    ids::ElementId,
    layout::LayoutTree,
    var::State,
    window::platform_window::PlatformWindowId,
};
use rustc_hash::FxHashMap;

/// One element in the preorder component hierarchy exposed to the Devtools TreeView.
#[derive(Clone, Debug, PartialEq)]
pub struct DevtoolsTreeElement {
    pub depth: usize,
    /// Whether this element is currently excluded from layout by its own or an ancestor's
    /// visibility state.
    pub hidden: bool,
    pub selection: DevtoolsSelection,
}

/// Framework-neutral tree snapshot consumed by the component-library Devtools UI.
#[derive(Clone, Debug, PartialEq)]
pub struct DevtoolsTreeSnapshot {
    pub window_id: PlatformWindowId,
    pub elements: Vec<DevtoolsTreeElement>,
}

impl DevtoolsTreeSnapshot {
    pub(super) fn has_same_projection(&self, other: &Self) -> bool {
        self.window_id == other.window_id
            && self.elements.len() == other.elements.len()
            && self
                .elements
                .iter()
                .zip(&other.elements)
                .all(|(left, right)| {
                    left.depth == right.depth
                        && left.hidden == right.hidden
                        && left.selection.window_id == right.selection.window_id
                        && left.selection.element_id == right.selection.element_id
                        && left.selection.trace_ordinal == right.selection.trace_ordinal
                        && left.selection.widget == right.selection.widget
                        && left.selection.component_path == right.selection.component_path
                        && left.selection.source == right.selection.source
                })
    }
}

pub(super) fn describe_tree<W: Widget + WidgetTraceCollect>(
    root: &W,
    tree: &LayoutTree,
    window_id: PlatformWindowId,
) -> crate::errors::Result<DevtoolsTreeSnapshot> {
    let mut trace_ordinals = FxHashMap::<ElementId, usize>::default();
    let elements: crate::errors::Result<_> = root
        .collect_widget_trace()
        .into_iter()
        .map(|trace| {
            let trace_ordinal = {
                let next = trace_ordinals.entry(trace.id).or_default();
                let current = *next;
                *next += 1;
                current
            };
            // A live trace without paint geometry is valid; a removed layout node is not.
            // Propagate the inspection error instead of fabricating an all-zero style snapshot.
            let computed = computed_style(tree, trace.id)?;
            let hidden = !tree.get_visible(trace.id)?;
            Ok(DevtoolsTreeElement {
                depth: trace.trace.matches('.').count(),
                hidden,
                selection: DevtoolsSelection {
                    window_id,
                    element_id: trace.id,
                    trace_ordinal,
                    widget: short_type_name(trace.widget).to_string(),
                    component_path: trace.trace,
                    source: DevtoolsSource {
                        file: trace.source.file.to_string(),
                        line: trace.source.line,
                        column: trace.source.column,
                    },
                    bounds: if hidden { [0.0; 4] } else { trace.bounds },
                    computed,
                    style: trace.style,
                },
            })
        })
        .collect();
    Ok(DevtoolsTreeSnapshot {
        window_id,
        elements: elements?,
    })
}

pub(super) fn selection_in_tree(
    tree: &DevtoolsTreeSnapshot,
    target: ElementId,
) -> Option<DevtoolsSelection> {
    tree.elements
        .iter()
        .rev()
        .find(|element| element.selection.element_id == target)
        .map(|element| element.selection.clone())
}

pub(super) fn reconcile_selection_from_tree(
    state: &State<Option<DevtoolsSelection>>,
    tree: &DevtoolsTreeSnapshot,
) {
    let Some(current) = state.get_ref().clone() else {
        return;
    };
    if current.window_id != tree.window_id {
        return;
    }
    // A removed trace row is no longer selected. Guessing another row by type or by the shared
    // layout ID can silently move the editor from a component to its concrete root.
    let refreshed = tree
        .elements
        .iter()
        .find(|element| {
            element.selection.is_same_trace(&current)
                && element.selection.widget == current.widget
                && element.selection.source == current.source
        })
        .map(|element| element.selection.clone());
    state.set_if_changed(refreshed);
}

pub(super) struct CachedTreeLookup {
    pub(super) selection: Option<DevtoolsSelection>,
    pub(super) needs_rebuild: bool,
}

pub(super) fn cached_tree_lookup(
    tree: Option<&DevtoolsTreeSnapshot>,
    window_id: PlatformWindowId,
    target: Option<ElementId>,
    structure_is_current: bool,
) -> CachedTreeLookup {
    if !structure_is_current {
        return CachedTreeLookup {
            selection: None,
            needs_rebuild: true,
        };
    }
    let Some(tree) = tree.filter(|tree| tree.window_id == window_id) else {
        return CachedTreeLookup {
            selection: None,
            needs_rebuild: true,
        };
    };
    let selection = target.and_then(|target| selection_in_tree(tree, target));
    CachedTreeLookup {
        needs_rebuild: target.is_some() && selection.is_none(),
        selection,
    }
}

pub(super) fn short_type_name(name: &str) -> &str {
    // Generic arguments have their own module paths; only shorten the outer widget type.
    let outer = name.split_once('<').map_or(name, |(outer, _)| outer);
    outer.rsplit_once("::").map_or(outer, |(_, name)| name)
}
