//! Tileink is the rendering backend boundary for gfx_ui.
//!
//! New render code should import drawing types from this module instead of
//! depending on a concrete renderer crate directly.

pub use peniko::{
    Color as PaintColor, ColorStop, Compose, Extend, Gradient as PaintGradient, Mix, kurbo,
};
pub use tileink::{
    Brush, CandleStick, Canvas, CanvasSurface, DrawBatch, ExternalTextureHistoryId, FillRule,
    Filter, FrameProfile, Image, IncrementalRenderStats, Radius, Region, RetainedLayerDescriptor,
    RetainedNodeId, RetainedParent, RetainedScene, RetainedSceneError, ScrollReuse, Sdf, SdfArc,
    SdfArcShadow, SdfCallout, SdfCalloutShadow, SdfCalloutSide, SdfCalloutStroke, SdfCalloutTail,
    SdfCircle, SdfCircleShadow, SdfCircleStroke, SdfDashLine, SdfLine, SdfLineCap, SdfLineShadow,
    SdfRect, SdfRectShadow, SdfRectStroke, SdfStar, SdfStarStroke, SdfTriangle, ShadowOptions,
    StrokeWidths, SvgError, SvgOptions, TextAttrs, TextCompositeMode, TextContext, TextFontSystem,
    TextLayout, TextLayoutOptions, TextLayoutRun, TextRasterOptions, TextSubpixelMode, TextWeight,
    TextWrap,
};

pub const RENDER_TOLERANCE: f64 = 0.25;

pub(crate) use super::gpu::renderer::FrameRenderer;
pub use tileink::{NativeBackend, NativeContext, NativeContextOptions, NativeRenderer};
pub(crate) use tileink::{ShaderInput, ShaderProgram, ShaderSources};
