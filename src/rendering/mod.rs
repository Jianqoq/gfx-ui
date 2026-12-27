pub mod backend;
pub mod capture;
pub mod config;
pub(crate) mod gpu;
pub mod image_registry;
mod layout_layer;
pub use layout_layer::{
    FractionalLayoutBatch, FractionalLayoutLayer, FractionalPaintChunk, FractionalPaintComposition,
};
pub(crate) mod profile_overlay;
pub(crate) mod profile_overlay_paint;
pub mod recording;
pub(crate) mod retained_frame;
pub(crate) mod screenshot;

pub(crate) mod target_capacity;
