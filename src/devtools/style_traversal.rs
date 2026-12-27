use super::{
    DevtoolsOverrideError, DevtoolsSelection, DevtoolsStyleProperty, DevtoolsStyleSnapshot,
    DevtoolsTraceKey,
};
use crate::{
    build::{Widget, WidgetTraceCollect},
    ids::ElementId,
    var::State,
    window::platform_window::PlatformWindowId,
};
use rustc_hash::FxHashMap;

enum DevtoolsStyleOperation<'a> {
    Sync {
        values: &'a FxHashMap<DevtoolsStyleProperty, f32>,
        clear_first: bool,
    },
    Clear,
}

#[derive(Clone, Copy)]
struct DevtoolsTraceCursor {
    target: DevtoolsTraceKey,
    matching_element_ordinal: usize,
}

impl DevtoolsTraceCursor {
    fn new(target: DevtoolsTraceKey) -> Self {
        Self {
            target,
            matching_element_ordinal: 0,
        }
    }

    fn matches_id(&mut self, id: ElementId) -> bool {
        if id != self.target.element.element_id {
            return false;
        }
        let ordinal = self.matching_element_ordinal;
        self.matching_element_ordinal += 1;
        ordinal == self.target.trace_ordinal
    }

    fn matches<W: Widget>(&mut self, widget: &W) -> bool {
        self.matches_id(widget.id())
    }

    fn matches_erased(&mut self, widget: &dyn crate::build::WidgetTraceTarget) -> bool {
        self.matches_id(widget.trace_id())
    }
}

/// Mutable preorder cursor used by generated widget-trace traversal.
#[doc(hidden)]
pub struct DevtoolsStyleTraversal<'a> {
    cursor: DevtoolsTraceCursor,
    operation: DevtoolsStyleOperation<'a>,
    result: Option<Result<(), DevtoolsOverrideError>>,
}

impl<'a> DevtoolsStyleTraversal<'a> {
    pub(super) fn sync(
        target: DevtoolsTraceKey,
        values: &'a FxHashMap<DevtoolsStyleProperty, f32>,
        clear_first: bool,
    ) -> Self {
        Self {
            cursor: DevtoolsTraceCursor::new(target),
            operation: DevtoolsStyleOperation::Sync {
                values,
                clear_first,
            },
            result: None,
        }
    }

    pub(super) fn clear(target: DevtoolsTraceKey) -> Self {
        Self {
            cursor: DevtoolsTraceCursor::new(target),
            operation: DevtoolsStyleOperation::Clear,
            result: None,
        }
    }

    fn visit_widget<W: Widget>(&mut self, widget: &mut W) -> bool {
        if self.result.is_some() {
            return true;
        }
        if !self.cursor.matches(widget) {
            return false;
        }
        self.result = Some(match &self.operation {
            DevtoolsStyleOperation::Sync {
                values,
                clear_first,
            } => {
                if *clear_first {
                    widget.clear_devtools_style_overrides();
                }
                let mut result = Ok(());
                for (&property, &value) in *values {
                    if let Err(error) = widget.set_devtools_style_override(property, value) {
                        result = Err(error);
                        break;
                    }
                }
                result
            }
            DevtoolsStyleOperation::Clear => {
                widget.clear_devtools_style_overrides();
                Ok(())
            }
        });
        true
    }

    fn visit_erased_widget(&mut self, widget: &mut dyn crate::build::WidgetTraceTarget) -> bool {
        if self.result.is_some() {
            return true;
        }
        if !self.cursor.matches_erased(widget) {
            return false;
        }
        self.result = Some(match &self.operation {
            DevtoolsStyleOperation::Sync {
                values,
                clear_first,
            } => {
                if *clear_first {
                    widget.clear_trace_style_overrides();
                }
                let mut result = Ok(());
                for (&property, &value) in *values {
                    if let Err(error) = widget.set_trace_style_override(property, value) {
                        result = Err(error);
                        break;
                    }
                }
                result
            }
            DevtoolsStyleOperation::Clear => {
                widget.clear_trace_style_overrides();
                Ok(())
            }
        });
        true
    }

    pub(super) fn finish(self) -> Option<Result<(), DevtoolsOverrideError>> {
        self.result
    }
}

impl crate::build::WidgetTraceMutVisitor for DevtoolsStyleTraversal<'_> {
    fn visit<W: Widget>(&mut self, widget: &mut W) -> bool {
        self.visit_widget(widget)
    }

    fn visit_erased(&mut self, widget: &mut dyn crate::build::WidgetTraceTarget) -> bool {
        self.visit_erased_widget(widget)
    }

    fn is_complete(&self) -> bool {
        self.result.is_some()
    }
}

struct DevtoolsStyleSnapshotTraversal {
    cursor: DevtoolsTraceCursor,
    result: Option<DevtoolsStyleSnapshot>,
}

impl DevtoolsStyleSnapshotTraversal {
    fn new(target: DevtoolsTraceKey) -> Self {
        Self {
            cursor: DevtoolsTraceCursor::new(target),
            result: None,
        }
    }
}

impl crate::build::WidgetTraceMutVisitor for DevtoolsStyleSnapshotTraversal {
    fn visit<W: Widget>(&mut self, widget: &mut W) -> bool {
        if self.result.is_some() {
            return true;
        }
        if !self.cursor.matches(widget) {
            return false;
        }
        self.result = Some(widget.devtools_style_snapshot());
        true
    }

    fn visit_erased(&mut self, widget: &mut dyn crate::build::WidgetTraceTarget) -> bool {
        if self.result.is_some() {
            return true;
        }
        if !self.cursor.matches_erased(widget) {
            return false;
        }
        self.result = Some(widget.trace_style_snapshot());
        true
    }

    fn is_complete(&self) -> bool {
        self.result.is_some()
    }
}

pub(super) fn refresh_style_snapshot<W: Widget + WidgetTraceCollect>(
    state: &State<Option<DevtoolsSelection>>,
    window_id: PlatformWindowId,
    root: &mut W,
) -> Option<DevtoolsSelection> {
    let mut selection = state
        .get_ref()
        .clone()
        .filter(|selection| selection.window_id == window_id)?;
    let mut traversal = DevtoolsStyleSnapshotTraversal::new(selection.trace_key());
    root.visit_widget_trace_mut(&mut traversal);
    if let Some(style) = traversal.result {
        if selection.style != style {
            selection.style = style;
            state.set(Some(selection.clone()));
        }
        return Some(selection);
    }
    None
}
