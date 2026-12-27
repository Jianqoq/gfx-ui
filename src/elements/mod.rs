pub(crate) mod base;
pub(crate) mod build;
pub(crate) mod callout;
pub(crate) mod canvas_layers_view;
pub(crate) mod canvas_view;
pub(crate) mod checkerboard;
pub(crate) mod circle;
mod dyn_widget;
pub(crate) mod empty;
pub(crate) mod geometry;
pub(crate) mod geometry_reader;
pub use geometry_reader::{ElementGeometry, GeometryHandle};
#[cfg(test)]
mod geometry_tests;
pub(crate) mod icon;
mod icon_model;
mod paint_order;
mod pixel_snap;
pub(crate) use pixel_snap::PixelSnapReference;
pub(crate) mod rect;
pub(crate) mod retained_layer_revision;
pub(crate) mod scene_cache;
pub(crate) mod scroll_bar;
mod subtree_opacity;
pub(crate) mod svg;
pub(crate) mod text;
pub(crate) mod triangle;

pub use crate::elements::callout::{Callout, CalloutShadow, CalloutSide, CalloutTail};
pub use crate::elements::canvas_layers_view::{
    CanvasLayer, CanvasLayerClip, CanvasLayerId, CanvasLayersScene, CanvasLayersSceneError,
    CanvasLayersView,
};
pub use crate::elements::canvas_view::{CanvasMetrics, CanvasScene, CanvasView};
pub use crate::elements::checkerboard::Checkerboard;
pub use crate::elements::circle::Circle;
pub use crate::elements::dyn_widget::{
    ChildPaintPhase, DynChildId, DynChildOrder, DynChildren, DynChildrenHandle, DynMutationBatch,
    DynMutationError, DynMutationOutcome, DynMutationPhase, DynMutationTicket, DynSlot,
    DynSlotHandle,
};
pub use crate::elements::empty::Empty;
pub use crate::elements::icon::Icon;
pub use crate::elements::icon::brush_to_icon_brush;
pub use crate::elements::icon_model::{
    IconBrush, IconBrushExtend, IconBrushSampling, IconDrawCommand, IconDrawList, IconFillRule,
    IconGradientStop, IconLineCap, IconLineJoin, IconPath, IconPathCommand,
};
pub use crate::elements::rect::{Rect, RectPixelSnapGrid};
pub use crate::elements::scroll_bar::{
    ScrollAxis, ScrollBar, ScrollBarPressMotion, ScrollBarX, ScrollBarY, ScrollController,
    ScrollControllerX, ScrollControllerY, ScrollHorizontal, ScrollVertical,
};
pub use crate::elements::svg::{
    Svg, SvgChildPlacement, SvgDescendantDefaults, SvgDescendantStyle, SvgDocument,
};
pub use crate::elements::text::{
    Text, TextEditHandle, TextGroupSelection, TextLineClampMarker, TextPreparedLayout,
    TextRangeGeometry, TextSelection, TextSelectionBox, TextSelectionCommands,
    TextSelectionDocument, TextSelectionGroup, TextSelectionHandle, TextSelectionHost,
    TextSelectionMember, TextSelectionPoint, TextSelectionPolicy, TextSelectionPolicyReading,
    TextSelectionSeparator, TextSelectionStyle, TextUserSelect, TextWordSelectionRule,
};
pub use crate::elements::triangle::{Triangle, TriangleDirection};
