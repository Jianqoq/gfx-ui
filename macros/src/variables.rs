use proc_macro2::{Span, TokenStream};
use syn::Ident;

pub struct VarNames {
    pub build_ctx: Ident,
    pub render_ctx: Ident,
    pub scene_ctx: Ident,
    pub bg_x: Ident,
    pub bg_y: Ident,
    pub visible: Ident,
}

impl Default for VarNames {
    fn default() -> Self {
        Self {
            build_ctx: Ident::new("build_ctx", Span::call_site()),
            render_ctx: Ident::new("render_ctx", Span::call_site()),
            scene_ctx: Ident::new("scene_ctx", Span::call_site()),
            bg_x: Ident::new("bg_x", Span::call_site()),
            bg_y: Ident::new("bg_y", Span::call_site()),
            visible: Ident::new("visible", Span::call_site()),
        }
    }
}

pub struct RustPaths {
    pub widget: TokenStream,
    pub build: TokenStream,
    pub render: TokenStream,
    pub scene_ctx: TokenStream,
    pub scene_info: TokenStream,
    pub box_hit_test_result: TokenStream,
    pub layout_helper: TokenStream,
    pub layout: TokenStream,
    pub element_id: TokenStream,
    pub clippable: TokenStream,
    pub app: TokenStream,
    pub app_visitor: TokenStream,
    pub opacity: TokenStream,
    pub errors: TokenStream,
    pub clip_region: TokenStream,
    pub hit_test_entry: TokenStream,
    pub pointer_events: TokenStream,
    pub widget_trace: TokenStream,
    pub widget_trace_node: TokenStream,
    pub widget_trace_field: TokenStream,
    pub widget_trace_structure: TokenStream,
    pub widget_source: TokenStream,
    pub state_cell: TokenStream,
    pub affine: TokenStream,
}
