extern crate self as gfx_ui;

pub(crate) mod accessibility;
pub mod clipboard;
pub mod command;
pub mod core;
pub mod devtools;
pub mod drag_drop;
pub mod elements;
pub mod errors;
mod frame;
pub mod history;
pub mod hit_test;
pub mod input;
pub mod interaction;
pub mod layout;
pub mod motion;
pub mod platform;
pub(crate) mod renderer;
pub mod rendering;
pub mod resource;
pub mod scene;
pub mod semantics;
pub mod testing;
pub(crate) mod text_sys;
pub mod utils;
pub mod var;
pub(crate) mod window;
pub mod text {
    pub use crate::elements::text::{TextInlineObject, TextInlinePlacement, TextWrapExclusion};
    pub use crate::text_sys::align::{TextAlign, TextAlignDirection, TextDirection};
    pub use crate::text_sys::decoration::{
        InvalidTextUnderline, TextUnderline, TextUnderlinePaint,
    };
    pub use crate::text_sys::ellipsize::TextEllipsize;
    pub use crate::text_sys::family::{Family, OpticalFont, OpticalFontFamily};
    pub use crate::text_sys::features::{FontFeature, FontFeatureTag, FontFeatures};
    pub use crate::text_sys::glyph_fill::TextGlyphFill;
    pub use crate::text_sys::overflow::TextOverflow;
    pub use crate::text_sys::rich::{RichText, TextSpan, TextSpanStyle};
    pub use crate::text_sys::span_paint::{TextSpanPaint, TextSpanPaints};
    pub use crate::text_sys::stretch::TextStretch;
    pub use crate::text_sys::style::{
        TextBaselineFit, TextColorReading, TextColorScope, TextLineHeight, TextSelectionColors,
        TextStyle, TextStyleInheritance, TextStyleOverlay, TextStyleReading, TextStyleScope,
    };
    pub use crate::text_sys::weight::TextWeight;
    pub use crate::text_sys::wrap::{TextWrap, TextWrapStyle};
    pub use tileink::{text_hit, text_layout_runs};
    pub use unicode_script::Script as FontScript;
}

pub mod ui {
    pub use crate::window::surface_sizes::SurfaceSizes;
    pub use crate::window::ui::UI;
    pub use crate::window::ui::UIBuilder;
}

pub mod build {
    #[doc(hidden)]
    pub use crate::elements::build::{
        HitPeers, HitRootPeers, JoinedPeers, RenderPeers, RenderRootPeers, RootPeer, RootPeerOrder,
        RootPeerOrders, RootPeers, hit_opaque, render_opaque,
    };

    pub use crate::core::RenderCtx;
    pub use crate::elements::base::ElementBase;
    pub use crate::elements::base::InteractionHandle;
    pub use crate::elements::build::BuildContext;
    pub use crate::elements::build::Clippable;
    pub use crate::elements::build::ElementSetup;
    #[doc(hidden)]
    pub use crate::elements::build::FrameWidget;
    pub use crate::elements::build::Opacitable;
    pub use crate::elements::build::SceneInfo;
    pub use crate::elements::build::WidgetInit;
    pub use crate::elements::build::WidgetSource;
    pub use crate::elements::build::WidgetTrace;
    pub use crate::elements::build::WidgetTraceCollect;
    pub use crate::elements::build::WidgetTraceField;
    #[doc(hidden)]
    pub use crate::elements::build::WidgetTraceMutVisitor;
    pub use crate::elements::build::WidgetTraceNode;
    #[doc(hidden)]
    pub use crate::elements::build::WidgetTraceStructure;
    #[doc(hidden)]
    pub use crate::elements::build::WidgetTraceTarget;
    pub use crate::elements::build::{
        EventHandler, MotionValues, Widget, WidgetEventBindings, WidgetEventWriter,
    };
    pub use crate::frame::FrameCallbackTrigger;
    pub use crate::interaction::PointerObserver;
    pub use crate::rendering::recording::{
        Recording, RecordingResultExt, RecordingScopeExt, RecordingStop,
    };
    pub use crate::scene::event_hooks::HandlerScope;
}

pub mod app {
    pub use crate::rendering::config::{PresentMode, PresentationConfig, RenderConfig};
    pub use crate::scene::scene::Scene;
    pub use crate::scene::scene_ctx::SceneCtx;
    pub use crate::utils::flags::window::WindowFlags;
    pub use crate::window::multi_window::App;
    pub use crate::window::multi_window::AppVisitor;
    pub use crate::window::platform_event_loop::EventLoopHandle;
    pub use crate::window::platform_window::PlatformWindowId;
    pub use crate::window::runner::AppRunner;
    pub use crate::window::window::Window;
    pub use crate::window::window::WindowConfig;
}

pub mod automation {
    pub use crate::window::automation::{
        AutomationActionOutcome, AutomationActionReport, AutomationAssertionError,
        AutomationElement, AutomationExpectation, AutomationFailureArtifacts, AutomationScenario,
        AutomationScenarioError, AutomationScenarioReport, AutomationSelector,
        AutomationStepFailure, AutomationStepReport, AutomationWaitCondition, AutomationWaitMatch,
        AutomationWaitTarget, ResizeEdge, Screenshot, ScreenshotRegion, UiAction, UiActionOutput,
        UiAutomation, UiAutomationError, WaitForAbsence, WaitForAll, WaitForAny, WaitForElement,
    };
}

pub mod message {
    pub use crate::window::message::MessageBusBuilder;
    pub use crate::window::message::MessageHandlers;
    pub use crate::window::message::Receiver as MessageReceiver;
    pub use crate::window::message::Sender as MessageSender;
    pub use crate::window::message::WakeSender;
}

pub mod ids {
    pub use crate::core::id::ElementId;
}

pub mod macros {
    pub use macros::WidgetTrace;
    pub use macros::app;
    pub use macros::app_fn;
    pub use macros::auto_hit_test;
    pub use macros::component;
    pub use macros::component_fn;
    pub use macros::run_app;
}

pub mod props {
    pub use crate::elements::rect::BackgroundClip;
    pub use crate::elements::rect::BorderRadius;
    pub use crate::elements::rect::BorderStyle;
    pub use crate::elements::rect::BorderWidths;
    pub use crate::elements::rect::LiquidGlass;
    pub use crate::elements::rect::RectProps;
    pub use crate::elements::rect::draw_rect_props;
    pub use crate::elements::rect::{
        RectOutlineLayer, RectShadow, RectShadowKind, RectShadowLayer,
    };
}

pub mod prelude {
    pub use crate::utils::prelude::*;
}

pub mod lib {
    pub use cosmic_text;
    pub use glam;
    pub use peniko;
    pub use taffy;
    pub use tileink;
    pub use tokio;
}

pub use crate::command::{
    Command, CommandCatalog, CommandCatalogEntry, CommandId, CommandInvoked, CommandSource, Keymap,
    KeymapError, KeymapOverride, KeymapProfile, Shortcut, ShortcutKey,
};
pub use crate::motion::binding::MotionPolicy;
pub use crate::utils::brush::{Brush, BrushInterpolationError};
pub use crate::utils::color::{Color, ColorInterpolationError, InvalidAlpha};
