use std::collections::HashMap;

mod conditions;

use crate::{
    ComponentArgs,
    keyword::KeyWord,
    variables::{RustPaths, VarNames},
    widget_trace::trace_field_name,
};
use proc_macro2::Span;
use quote::quote;
use syn::{Data, DeriveInput, Expr, Field, Fields, FieldsNamed, Ident, Type, parse_quote};

pub struct FieldInfo {
    pub ty: Type,
    pub attribute: FieldAttribute,
    pub ops: Vec<FieldOp>,
}

impl FieldInfo {
    /// Returns the overlay z_index if this field has `#[overlay]` or `#[overlay(N)]`, else `None`.
    pub fn overlay_z_index(&self) -> Option<i32> {
        self.ops.iter().find_map(|op| {
            if let FieldOp::Overlay(z) = op {
                Some(*z)
            } else {
                None
            }
        })
    }

    /// Returns the portal z-index if this field has `#[portal]` or `#[portal(N)]`.
    pub fn portal_z_index(&self) -> Option<i32> {
        self.ops.iter().find_map(|op| {
            if let FieldOp::Portal(z) = op {
                Some(*z)
            } else {
                None
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldAttribute {
    Child,
    Default { value: Box<syn::Expr> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldOp {
    /// Renders this field as an overlay above normal children.
    ///
    /// The `z_index` value is relative to sibling overlays within the same parent:
    /// overlays are sorted by `z_index` (ascending) and rendered in that order,
    /// so a higher `z_index` appears on top. Use `#[overlay]` for the default
    /// `z_index` of `0`, or `#[overlay(N)]` to specify an explicit integer level.
    Overlay(i32),
    /// Lifts this statically owned field into the window-level portal pass.
    Portal(i32),
    Clip,
    Opacity,
    /// Applies this node's local affine to its complete child hierarchy.
    ViewTransform,
}

fn parse_named_fields(fields: &FieldsNamed) -> syn::Result<HashMap<Ident, FieldInfo>> {
    let mut field_infos = HashMap::new();
    for field in &fields.named {
        field_infos.insert(field.ident.clone().unwrap(), parse_named_field(field)?);
    }
    Ok(field_infos)
}

fn parse_named_field(field: &Field) -> syn::Result<FieldInfo> {
    let ty: Type = field.ty.clone();
    let mut default_value: Option<Box<Expr>> = None;
    let mut has_child: bool = false;
    let mut ops: Vec<FieldOp> = Vec::new();
    let attribute;
    for attr in &field.attrs {
        match &attr.meta {
            syn::Meta::Path(path) => {
                if path.is_ident(KeyWord::CHILD) {
                    has_child = true;
                } else if path.is_ident(KeyWord::DEFAULT) {
                    return Err(syn::Error::new_spanned(
                        &field.ident,
                        format!("please use #[{}(...)] instead", KeyWord::DEFAULT),
                    ));
                } else if path.is_ident(KeyWord::OVERLAY) {
                    ops.push(FieldOp::Overlay(0));
                } else if path.is_ident(KeyWord::PORTAL) {
                    ops.push(FieldOp::Portal(0));
                } else if path.is_ident(KeyWord::CLIP) {
                    ops.push(FieldOp::Clip);
                } else if path.is_ident(KeyWord::VIEW_TRANSFORM) {
                    ops.push(FieldOp::ViewTransform);
                } else if path.is_ident(KeyWord::OPACITY) {
                    ops.push(FieldOp::Opacity);
                }
            }
            syn::Meta::List(meta_list) => {
                if meta_list.path.is_ident(KeyWord::DEFAULT) {
                    default_value = Some(Box::new(attr.parse_args()?));
                } else if meta_list.path.is_ident(KeyWord::OVERLAY) {
                    let z_index = meta_list.parse_args::<syn::LitInt>().map_err(|_| {
                        syn::Error::new_spanned(
                            &field.ident,
                            format!(
                                "invalid argument of #[{}(...)]: must be an integer z_index",
                                KeyWord::OVERLAY
                            ),
                        )
                    })?;
                    ops.push(FieldOp::Overlay(z_index.base10_parse::<i32>()?));
                } else if meta_list.path.is_ident(KeyWord::PORTAL) {
                    let z_index = meta_list.parse_args::<syn::LitInt>().map_err(|_| {
                        syn::Error::new_spanned(
                            &field.ident,
                            format!(
                                "invalid argument of #[{}(...)]: must be an integer z_index",
                                KeyWord::PORTAL
                            ),
                        )
                    })?;
                    ops.push(FieldOp::Portal(z_index.base10_parse::<i32>()?));
                }
            }
            syn::Meta::NameValue(_) => {}
        }
    }

    match default_value {
        Some(value) => {
            if has_child {
                return Err(syn::Error::new_spanned(
                    &field.ident,
                    format!(
                        "#[{}(...)] cannot be used with #[{}(...)]",
                        KeyWord::DEFAULT,
                        KeyWord::CHILD,
                    ),
                ));
            }
            attribute = FieldAttribute::Default { value };
        }
        None => {
            if has_child {
                attribute = FieldAttribute::Child;
            } else {
                return Err(syn::Error::new_spanned(
                    &field.ident,
                    format!(
                        "use #[{}] to simply mark the field as a child",
                        KeyWord::CHILD,
                    ),
                ));
            }
        }
    }

    Ok(FieldInfo { ty, attribute, ops })
}

pub fn impl_component(
    args: ComponentArgs,
    input: &DeriveInput,
    var_names: &VarNames,
    rust_paths: &RustPaths,
) -> syn::Result<proc_macro2::TokenStream> {
    let fields = get_named_fields(input)?;
    let field_infos = parse_named_fields(&fields)?;
    validate_portals(&args, &field_infos)?;
    let args = args.resolve(&field_infos)?;
    let (build_codes, default_codes, default_fields) =
        generate_build_stmts(&fields, &field_infos, var_names, rust_paths)?;
    let no_self_set_children = args.set_children(&var_names.build_ctx);
    let drop_children = args.drop(&var_names.build_ctx);
    let drop_events = args.drop_events(&var_names.build_ctx);
    let teardown_events = args
        .teardown_events
        .as_ref()
        .map(|method| quote! { self.#method(); });
    let drop_animations = args.drop_animations(&var_names.build_ctx);
    let interaction_transform = Ident::new("interaction_transform", Span::call_site());
    let bind_interaction_transform = args.bind_interaction_transform(&interaction_transform);
    let state_cell_path = &rust_paths.state_cell;
    let affine_path = &rust_paths.affine;
    let parent_visible = &var_names.visible;
    let rebuild_children = args.before_compute_layout(&var_names.build_ctx, parent_visible);
    let prepare = args.prepare.as_ref().map(|prepare| {
        let ctx = &var_names.build_ctx;
        quote! { self.#prepare(#ctx)?; }
    });
    let after_prepare = args.after_prepare.as_ref().map(|method| {
        let ctx = &var_names.build_ctx;
        quote! { self.#method(&*#ctx)?; }
    });
    let update_scene_children = args.after_compute_layout(var_names, rust_paths);
    let render_children = args.render(var_names, rust_paths);
    let refresh_peer_orders = args.hierarchy.refresh_peer_orders(var_names, rust_paths);
    let root_peer_methods = args.hierarchy.root_peer_methods(var_names, rust_paths);
    let drag_preview_source = Ident::new("drag_preview_source", Span::call_site());
    let render_drag_preview = args.render_drag_preview(&drag_preview_source, var_names, rust_paths);
    let render_drag_preview_companions =
        args.render_drag_preview_companions(&drag_preview_source, var_names);
    let hit_test_children = args.hierarchy.hit_access(
        quote! {clip_region},
        var_names,
        rust_paths,
        &|name| quote! {self.#name},
        &quote! {&self.__gfx_ui_root_peer_orders},
    );
    let render_portals = args.render_portals(var_names, rust_paths);
    let hit_test_portals = args.hit_test_portals(rust_paths);

    let vis = &input.vis;
    let generics = &input.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let name = &input.ident;
    let root_field = args.root_field();
    let root_scene_x = Ident::new(&format!("bg_x_{root_field}"), Span::call_site());
    let root_scene_y = Ident::new(&format!("bg_y_{root_field}"), Span::call_site());
    let build_ctx = &var_names.build_ctx;
    let render_ctx = &var_names.render_ctx;
    let scene_ctx = &var_names.scene_ctx;
    let widget_path = &rust_paths.widget;
    let build_path = &rust_paths.build;
    let render_path = &rust_paths.render;
    let scene_ctx_path = &rust_paths.scene_ctx;
    let scene_info_path = &rust_paths.scene_info;
    let element_id_path = &rust_paths.element_id;
    let box_hit_test_result_path = &rust_paths.box_hit_test_result;
    let bg_x_name = &var_names.bg_x;
    let bg_y_name = &var_names.bg_y;
    let layout_helper_path = &rust_paths.layout_helper;
    let layout_path = &rust_paths.layout;
    let clippable_path = &rust_paths.clippable;
    let opacity_path = &rust_paths.opacity;
    let error_result_path = &rust_paths.errors;
    let clip_region_path = &rust_paths.clip_region;
    let widget_trace_path = &rust_paths.widget_trace;
    let widget_trace_node_path = &rust_paths.widget_trace_node;
    let widget_trace_field_path = &rust_paths.widget_trace_field;
    let widget_source_path = &rust_paths.widget_source;
    let struct_attrs = input
        .attrs
        .iter()
        .filter(|attr| !attr.path().is_ident(KeyWord::COMPONENT));
    let all_component_names = args.all_component_names();
    let widget_component_names = all_component_names;
    let widget_fields = args.all_component_fields();
    let has_direct_portal = widget_fields
        .iter()
        .any(|field| field.portal_z_index().is_some());
    let register_portal_owner = has_direct_portal.then(|| {
        quote! {
            #build_ctx.register_portal_owner(ret.id())?;
        }
    });
    // Component-owned resources belong to construction even when applications skip event setup.
    // Run after the complete hierarchy exists, inside the same rollback scope as child builds.
    let initialize = args
        .initialize
        .as_ref()
        .map(|method| quote! { ret.#method(#build_ctx)?; });
    let portal_child_types = widget_fields.iter().map(|field| &field.ty);
    let mut struct_fields = Vec::new();
    let mut props_fields = Vec::new();
    let mut layout_fields = Vec::new();
    let mut props_ref = Vec::new();
    let mut layout_ref = Vec::new();
    let mut props_layout_field_names = Vec::new();
    let mut trace_fields = Vec::new();
    for field in &fields.named {
        let field_name = field.ident.clone().expect("Field name should exist");
        let field_ty = &field.ty;
        let field_vis = &field.vis;
        let explicit_trace_name = trace_field_name(field)?;
        let auto_trace_name = if widget_component_names.contains(&field_name) {
            Some(field_name.to_string())
        } else {
            None
        };
        let trace_name = explicit_trace_name.or(auto_trace_name);

        let filtered_field_attrs = field
            .attrs
            .iter()
            .filter(|attr| {
                !attr.path().is_ident(KeyWord::DEFAULT)
                    && !attr.path().is_ident(KeyWord::CHILD)
                    && !attr.path().is_ident(KeyWord::OVERLAY)
                    && !attr.path().is_ident(KeyWord::PORTAL)
                    && !attr.path().is_ident(KeyWord::CLIP)
                    && !attr.path().is_ident(KeyWord::VIEW_TRANSFORM)
                    && !attr.path().is_ident(KeyWord::OPACITY)
                    && !attr.path().is_ident("widget_trace")
            })
            .collect::<Vec<_>>();

        if widget_component_names.contains(&field_name) {
            if let Some(trace_name) = trace_name {
                trace_fields.push((
                    field_name.clone(),
                    quote! { std::boxed::Box<#field_ty> },
                    trace_name,
                ));
            }
            props_fields.push(quote! {
                pub #field_name: <#field_ty as #widget_path>::Props<'a>
            });
            props_ref.push(quote! {
                #field_name: self.#field_name.props()
            });
            layout_fields.push(quote! {
                pub #field_name: <#field_ty as #widget_path>::Layout<'a>
            });
            layout_ref.push(quote! {
                #field_name: self.#field_name.layout()
            });
            props_layout_field_names.push(field_name.clone());
            struct_fields.push(quote! {
                #(#filtered_field_attrs)*
                #field_vis #field_name: std::boxed::Box<#field_ty>
            });
        } else {
            if let Some(trace_name) = trace_name {
                trace_fields.push((field_name.clone(), quote! { #field_ty }, trace_name));
            }
            struct_fields.push(quote! {
                #(#filtered_field_attrs)*
                #field_vis #field_name: #field_ty
            });
        }
    }
    let mut trace_generics = generics.clone();
    {
        let where_clause = trace_generics.make_where_clause();
        for (_, stored_ty, _) in &trace_fields {
            where_clause
                .predicates
                .push(parse_quote!(#stored_ty: #widget_trace_field_path));
        }
    }
    let (trace_impl_generics, trace_ty_generics, trace_where_clause) =
        trace_generics.split_for_impl();
    let trace_stmts = trace_fields.iter().map(|(field_name, _, trace_name)| {
        quote! {
            let field_trace = format!("{current_trace}.{}", #trace_name);
            let field_trace_start = traces.len();
            #widget_trace_field_path::collect_widget_trace_field(
                &self.#field_name,
                traces,
                &field_trace,
            );
            if let Some(field_root) = traces.get_mut(field_trace_start) {
                field_root.source = #widget_source_path::new(file!(), line!(), column!());
            }
        }
    });
    let trace_structure_path = &rust_paths.widget_trace_structure;
    let trace_structure_stmts = trace_fields.iter().map(|(field_name, _, trace_name)| {
        quote! {
            structure.record_label(#trace_name);
            #widget_trace_field_path::collect_widget_trace_structure(
                &self.#field_name,
                structure,
            );
        }
    });
    let trace_visit_stmts = trace_fields
        .iter()
        .map(|(field_name, _, _)| {
            quote! {
                #widget_trace_field_path::visit_widget_trace_field_mut(
                    &mut self.#field_name,
                    visitor,
                );
                if visitor.is_complete() {
                    return;
                }
            }
        })
        .collect::<Vec<_>>();
    let trace_visit_method = quote! {
        fn visit_widget_trace_children_mut<__Visitor: gfx_ui::build::WidgetTraceMutVisitor>(
            &mut self,
            visitor: &mut __Visitor,
        ) {
            #(#trace_visit_stmts)*
        }
    };
    let trace_impl = quote! {
        impl #trace_impl_generics #widget_trace_node_path for #name #trace_ty_generics #trace_where_clause {
            fn collect_widget_trace_children(
                &self,
                traces: &mut Vec<#widget_trace_path>,
                current_trace: &str,
            ) {
                #(#trace_stmts)*
            }

            fn collect_widget_trace_structure(
                &self,
                structure: &mut #trace_structure_path,
            ) {
                #(#trace_structure_stmts)*
            }

            fn widget_trace_source(&self) -> #widget_source_path {
                #widget_source_path::new(file!(), line!(), column!())
            }

            #trace_visit_method
        }
    };
    Ok(quote! {
        #(#struct_attrs)*
        #vis struct #name #generics #where_clause {
            #(#struct_fields,)*
            __gfx_ui_root_peer_orders: #build_path::RootPeerOrders,
        }

        impl #impl_generics #layout_helper_path for #name #ty_generics #where_clause {
            fn style_mut(&mut self) -> &mut #layout_path {
                self.#root_field.style_mut()
            }
            fn style(&self) -> &#layout_path {
                &self.#root_field.style()
            }
        }

        impl #impl_generics #widget_path for #name #ty_generics #where_clause {
            #root_peer_methods
            const HAS_PORTALS: bool = #has_direct_portal #( || <#portal_child_types as #widget_path>::HAS_PORTALS )*;

            fn root(&self) -> &impl #widget_path {
                self.#root_field.as_ref()
            }
            fn root_mut(&mut self) -> &mut impl #widget_path {
                self.#root_field.as_mut()
            }
            fn motion_base_values(&self)->#build_path::MotionValues {
                self.#root_field.motion_base_values()
            }
            fn bind_interaction_transform(
                &mut self,
                #interaction_transform: &#state_cell_path<#affine_path>,
            ) {
                #bind_interaction_transform
            }
            fn contains_point(&self, pos: (f32, f32)) -> #error_result_path::Result<bool> {
                self.#root_field.contains_point(pos)
            }
            fn hit_test(&self, result: &mut #box_hit_test_result_path, pos: (f32, f32), clip_region: Option<&#clip_region_path>) -> #error_result_path::Result<bool> {
                use #layout_helper_path;
                use #clippable_path;
                #hit_test_children
            }
            fn hit_test_portals(&self, result: &mut #box_hit_test_result_path, pos: (f32, f32)) -> #error_result_path::Result<bool> {
                use #layout_helper_path;
                use #clippable_path;
                #hit_test_portals
            }
            fn build(
                #build_ctx: &mut #build_path::BuildContext,
            ) -> #error_result_path::Result<std::boxed::Box<Self>> {
                use #layout_helper_path;
                #build_ctx.construct(|#build_ctx| {
                    #(#default_codes)*
                    let mut ret = std::boxed::Box::new(Self {
                        #(#build_codes,)*
                        #(#default_fields,)*
                        __gfx_ui_root_peer_orders: Default::default(),
                    });
                    #no_self_set_children
                    #register_portal_owner
                    #initialize
                    Ok(ret)
                })
            }

            fn after_compute_layout(
                &mut self,
                #scene_ctx: &mut #scene_ctx_path,
            ) -> #error_result_path::Result<#scene_info_path> {
                use #clippable_path;
                let (#bg_x_name, #bg_y_name) = #scene_ctx.parent_pos;
                #update_scene_children
                #refresh_peer_orders
                // External hierarchy children use this component as their layout parent. Return
                // the resolved root position, not the incoming parent position, through aliases.
                Ok(#scene_info_path {
                    x: #root_scene_x,
                    y: #root_scene_y
                })
            }

            fn begin_subtree_presentation(&mut self,#render_ctx:&mut #render_path)->#error_result_path::Result<bool> {
                self.#root_field.begin_subtree_presentation(#render_ctx)
            }
            fn end_subtree_presentation(&mut self,#render_ctx:&mut #render_path)->#error_result_path::Result<()> {
                self.#root_field.end_subtree_presentation(#render_ctx)
            }
            fn isolates_foreground(&self)->bool {
                self.#root_field.isolates_foreground()
            }
            fn render(&mut self, #render_ctx: &mut #render_path) -> #build_path::Recording {
                use #build_path::{RecordingResultExt as _, RecordingScopeExt as _};
                use #clippable_path;
                use #opacity_path;
                #render_children
                std::ops::ControlFlow::Continue(())
            }

            fn render_drag_preview(
                &mut self,
                #render_ctx: &mut #render_path,
                #drag_preview_source: #element_id_path,
            ) -> #build_path::Recording<bool> {
                use #build_path::{RecordingResultExt as _, RecordingScopeExt as _};
                use #clippable_path;
                use #opacity_path;
                #render_drag_preview
                std::ops::ControlFlow::Continue(false)
            }

            fn render_drag_preview_companions(
                &mut self,
                #render_ctx: &mut #render_path,
                #drag_preview_source: #element_id_path,
            ) -> #build_path::Recording {
                #render_drag_preview_companions
                std::ops::ControlFlow::Continue(())
            }

            fn render_portals(&mut self, #render_ctx: &mut #render_path) -> #build_path::Recording {
                use #build_path::{RecordingResultExt as _, RecordingScopeExt as _};
                use #clippable_path;
                use #opacity_path;
                #render_portals
                std::ops::ControlFlow::Continue(())
            }

            fn before_compute_layout(&mut self, #build_ctx: &mut #build_path::BuildContext, #parent_visible: bool) -> #error_result_path::Result<bool> {
                use #layout_helper_path;
                #prepare
                #rebuild_children
                #after_prepare
                Ok(#parent_visible && self.is_visible())
            }

            fn drop_widget(&mut self, #build_ctx: &mut #build_path::BuildContext) -> #error_result_path::Result<()> {
                let mut __gfx_ui_teardown_errors = #error_result_path::TeardownErrors::default();
                #drop_children
                __gfx_ui_teardown_errors.finish()
            }
            fn drop_events(&mut self, #build_ctx: &mut #build_path::BuildContext) -> #error_result_path::Result<()> {
                #teardown_events
                let mut __gfx_ui_teardown_errors = #error_result_path::TeardownErrors::default();
                #drop_events
                __gfx_ui_teardown_errors.finish()
            }
            fn drop_animations(&mut self, #build_ctx: &mut #build_path::BuildContext) -> #error_result_path::Result<()> {
                let mut __gfx_ui_teardown_errors = #error_result_path::TeardownErrors::default();
                #drop_animations
                __gfx_ui_teardown_errors.finish()
            }
        }
        #trace_impl
    })
}

fn validate_portals(
    args: &ComponentArgs,
    field_infos: &HashMap<Ident, FieldInfo>,
) -> syn::Result<()> {
    let hierarchy_fields = args
        .all_component_names()
        .into_iter()
        .map(|name| name.to_string())
        .collect::<std::collections::HashSet<_>>();
    let root = args.root_field();
    for (name, field) in field_infos {
        let portal_count = field
            .ops
            .iter()
            .filter(|op| matches!(op, FieldOp::Portal(_)))
            .count();
        if portal_count == 0 {
            continue;
        }
        if portal_count > 1 {
            return Err(syn::Error::new_spanned(
                name,
                "a field can have only one #[portal] attribute",
            ));
        }
        if name == root {
            return Err(syn::Error::new_spanned(
                name,
                "the component root cannot be a portal",
            ));
        }
        if !hierarchy_fields.contains(&name.to_string()) {
            return Err(syn::Error::new_spanned(
                name,
                "a portal field must appear in the component hierarchy",
            ));
        }
        if !matches!(field.attribute, FieldAttribute::Child) {
            return Err(syn::Error::new_spanned(
                name,
                "#[portal] requires a #[child] widget field",
            ));
        }
        if field.overlay_z_index().is_some() {
            return Err(syn::Error::new_spanned(
                name,
                "#[portal] cannot be combined with #[overlay]",
            ));
        }
    }
    Ok(())
}

fn get_named_fields(input: &DeriveInput) -> syn::Result<FieldsNamed> {
    match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => Ok(fields.clone()),
            _ => Err(syn::Error::new_spanned(
                &input.ident,
                "Only named fields supported",
            )),
        },
        _ => Err(syn::Error::new_spanned(
            &input.ident,
            "Only structs supported",
        )),
    }
}

fn generate_build_stmts(
    fields: &FieldsNamed,
    field_infos: &HashMap<Ident, FieldInfo>,
    var_names: &VarNames,
    rust_paths: &RustPaths,
) -> syn::Result<(
    Vec<proc_macro2::TokenStream>,
    Vec<proc_macro2::TokenStream>,
    Vec<proc_macro2::TokenStream>,
)> {
    fn generate_component_build(
        field_name: &Ident,
        field_type: &Type,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> proc_macro2::TokenStream {
        let widget = &rust_paths.widget;
        let ctx = &var_names.build_ctx;
        quote! {
            let mut #field_name = <#field_type as #widget>::build(
                #ctx,
            )?;
        }
    }

    let mut codes = Vec::new();
    let mut default_codes = Vec::new();
    let mut default_fields = Vec::new();
    // Construction follows declaration order, including dependencies between default values.
    // A field's conditional presence must also guard its initializer and constructor member.
    for field in &fields.named {
        let field_name = field.ident.as_ref().expect("named fields have identifiers");
        let field_info = &field_infos[field_name];
        let conditions = conditions::for_field(field)?;
        match &field_info.attribute {
            FieldAttribute::Child => {
                let build_stmt =
                    generate_component_build(field_name, &field_info.ty, var_names, rust_paths);
                codes.push(quote::quote! {
                    #(#conditions)*
                    #field_name: {
                        #build_stmt
                        #field_name
                    }
                })
            }
            FieldAttribute::Default { value } => {
                default_fields.push(quote! {
                    #(#conditions)*
                    #field_name
                });
                default_codes.push(quote! {
                    #(#conditions)*
                    let mut #field_name = {#value};
                });
            }
        }
    }

    Ok((codes, default_codes, default_fields))
}

#[cfg(test)]
mod tests;
