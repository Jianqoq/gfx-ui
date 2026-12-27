// MSVC prints a localized "creating import library" status line on successful proc-macro links.
// Nightly classifies that non-diagnostic stdout as a warning, so silence only this toolchain noise.
#![allow(linker_messages)]

mod app;
mod auto_hit_test;
mod component;
mod component_args;
mod keyword;
mod variables;
mod widget_trace;

use crate::{
    app::{AppArgs, AppMacroInput, generate_impl as generate_app_impl, strip_related_attrs},
    auto_hit_test::{AutoHitTestArgs, impl_auto_hit_test},
    component::impl_component,
    component_args::ComponentArgs,
    keyword::KeyWord,
    variables::{RustPaths, VarNames},
    widget_trace::impl_widget_trace,
};
use proc_macro::TokenStream;
use quote::quote;
use syn::{
    DeriveInput, ItemFn,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

fn get_rust_paths(internal: bool) -> RustPaths {
    let renderer_path = if internal {
        quote! { crate }
    } else {
        quote! { gfx_ui }
    };
    RustPaths {
        widget: quote! { #renderer_path::build::Widget },
        build: quote! { #renderer_path::build },
        render: quote! { #renderer_path::build::RenderCtx<'_> },
        scene_ctx: quote! { #renderer_path::app::SceneCtx<'_> },
        scene_info: quote! { #renderer_path::build::SceneInfo },
        box_hit_test_result: quote! { #renderer_path::hit_test::result::BoxHitTestResult },
        layout_helper: quote! { #renderer_path::layout::StyleExt },
        layout: quote! { #renderer_path::layout::Style },
        element_id: quote! { #renderer_path::ids::ElementId },
        clippable: quote! { #renderer_path::build::Clippable },
        app: quote! { #renderer_path::app::App },
        app_visitor: quote! { #renderer_path::app::AppVisitor },
        opacity: quote! { #renderer_path::build::Opacitable },
        errors: quote! { #renderer_path::errors },
        clip_region: quote! { #renderer_path::interaction::spatial_index::ClipRegion },
        hit_test_entry: quote! { #renderer_path::hit_test::result::HitTestEntry },
        pointer_events: quote! { #renderer_path::interaction::PointerEvents },
        widget_trace: quote! { #renderer_path::build::WidgetTrace },
        widget_trace_node: quote! { #renderer_path::build::WidgetTraceNode },
        widget_trace_field: quote! { #renderer_path::build::WidgetTraceField },
        widget_trace_structure: quote! { #renderer_path::build::WidgetTraceStructure },
        widget_source: quote! { #renderer_path::build::WidgetSource },
        state_cell: quote! { #renderer_path::var::StateCell },
        affine: quote! { #renderer_path::lib::peniko::kurbo::Affine },
    }
}

fn get_var_names() -> VarNames {
    VarNames::default()
}

#[proc_macro_attribute]
pub fn component(args: TokenStream, input: TokenStream) -> TokenStream {
    _component(false, args, input)
}

#[proc_macro_derive(WidgetTrace, attributes(widget_trace))]
pub fn derive_widget_trace(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match impl_widget_trace(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

#[proc_macro_attribute]
pub fn auto_hit_test(args: TokenStream, item: TokenStream) -> TokenStream {
    _auto_hit_test(false, args, item)
}

#[proc_macro_attribute]
pub fn auto_hit_test_internal(args: TokenStream, item: TokenStream) -> TokenStream {
    _auto_hit_test(true, args, item)
}

#[proc_macro_attribute]
pub fn component_internal(args: TokenStream, input: TokenStream) -> TokenStream {
    _component(true, args, input)
}

fn _component(internal: bool, args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as ComponentArgs);
    let input = parse_macro_input!(input as DeriveInput);
    let var_names = get_var_names();
    let rust_paths = get_rust_paths(internal);
    let tokens: proc_macro2::TokenStream =
        match impl_component(args, &input, &var_names, &rust_paths) {
            Ok(tokens) => tokens,
            Err(e) => e.to_compile_error(),
        };
    tokens.into()
}

fn _auto_hit_test(internal: bool, args: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as AutoHitTestArgs);
    let item = parse_macro_input!(item as ItemFn);
    let rust_paths = get_rust_paths(internal);
    match impl_auto_hit_test(args, item, &rust_paths) {
        Ok(tokens) => tokens.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

#[proc_macro]
pub fn component_fn(input: TokenStream) -> TokenStream {
    _component_fn(false, input)
}

#[proc_macro]
pub fn component_fn_internal(input: TokenStream) -> TokenStream {
    _component_fn(true, input)
}

fn _component_fn(internal: bool, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as ComponentMacroInput);
    let var_names = get_var_names();
    let rust_paths = get_rust_paths(internal);
    match impl_component(input.args, &input.item, &var_names, &rust_paths) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

#[proc_macro]
pub fn app_fn(input: TokenStream) -> TokenStream {
    _app_fn(false, input)
}

fn _app_fn(internal: bool, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as AppMacroInput);
    let item = strip_related_attrs(&input.item);
    let item_tokens = quote! { #item };

    match generate_app_impl(internal, &item, &input.args) {
        Ok(tokens) => quote! { #item_tokens #tokens }.into(),
        Err(error) => {
            let compile_error = error.to_compile_error();
            quote! { #item_tokens #compile_error }.into()
        }
    }
}

#[proc_macro_attribute]
pub fn run_app(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as ItemFn);
    let body = &input.block;
    let expanded = quote! {
        pub fn run_app() -> anyhow::Result<()> {
            #body
        }
    };
    expanded.into()
}

/// Implements `gfx_ui::app::App` for a named-field application struct.
///
/// `hierarchy` declares window ownership and its root receives the user-declared `args` type from
/// `AppRunner::run`, for example `#[app(hierarchy: main_window, args: &'a StartupConfig)]`.
#[proc_macro_attribute]
pub fn app(args: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as AppArgs);
    let input = parse_macro_input!(item as DeriveInput);
    let app_impl = generate_app_impl(false, &input, &args);
    let stripped_input = strip_related_attrs(&input);
    let item_tokens = quote! { #stripped_input };
    match app_impl {
        Ok(tokens) => quote! {
            #item_tokens
            #tokens
        }
        .into(),
        Err(err) => {
            let compile_error = err.to_compile_error();
            quote! {
                #item_tokens
                #compile_error
            }
            .into()
        }
    }
}

struct ComponentMacroInput {
    pub args: ComponentArgs,
    pub item: DeriveInput,
}

impl Parse for ComponentMacroInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let item: DeriveInput = input.parse()?;
        let args = required_attribute(&item, KeyWord::COMPONENT)?.parse_args()?;
        Ok(Self { args, item })
    }
}

// Function-like entry points require exactly one attribute. Discarding a parse failure or a
// missing attribute emitted empty/unimplemented output instead of the user's actual diagnostic.
fn required_attribute<'a>(item: &'a DeriveInput, name: &str) -> syn::Result<&'a syn::Attribute> {
    let mut attributes = item
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident(name));
    let attribute = attributes.next().ok_or_else(|| {
        syn::Error::new_spanned(item, format!("missing #[{name}(...)] attribute"))
    })?;
    if let Some(duplicate) = attributes.next() {
        return Err(syn::Error::new_spanned(
            duplicate,
            format!("duplicate #[{name}(...)] attribute"),
        ));
    }
    Ok(attribute)
}

#[cfg(test)]
mod tests;
