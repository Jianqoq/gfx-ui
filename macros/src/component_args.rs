use std::collections::HashMap;

use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{
    Error, Ident, Token, braced,
    parse::{Parse, ParseStream},
};

use crate::{
    KeyWord, RustPaths,
    component::{FieldInfo, FieldOp},
    variables::VarNames,
};

mod portal;
mod resolution;

#[derive(Debug, Clone)]
pub struct Node<Info = ()> {
    pub name: Ident,
    pub children: Vec<Node<Info>>,
    pub field_info: Info,
}

struct OrderedChildren<'a, Info> {
    normal: Vec<&'a Node<Info>>,
    overlays: Vec<(&'a Node<Info>, i32)>,
    portals: Vec<(&'a Node<Info>, i32)>,
}

impl<Info> Node<Info> {
    pub fn all_field_names(&self) -> Vec<Ident> {
        let mut names = vec![self.name.clone()];
        for child in &self.children {
            names.extend(child.all_field_names());
        }
        names
    }
}

impl<'info> Node<&'info FieldInfo> {
    fn ordered_children(&self) -> OrderedChildren<'_, &'info FieldInfo> {
        let mut normal = Vec::new();
        let mut overlays = Vec::new();
        let mut portals = Vec::new();
        for child in &self.children {
            let field_info = child.field_info;
            if let Some(z) = field_info.portal_z_index() {
                portals.push((child, z));
            } else if let Some(z) = field_info.overlay_z_index() {
                overlays.push((child, z));
            } else {
                normal.push(child);
            }
        }
        overlays.sort_by_key(|(_, z)| *z);
        portals.sort_by_key(|(_, z)| *z);
        OrderedChildren {
            normal,
            overlays,
            portals,
        }
    }

    pub fn drop_children(&self, build_context: &Ident) -> TokenStream2 {
        let mut code = TokenStream2::new();
        for child in &self.children {
            code.extend(child.drop_children(build_context));
        }
        let name = &self.name;
        code.extend(quote! {
            __gfx_ui_teardown_errors.record(self.#name.as_mut().drop_widget(#build_context));
        });
        code
    }
    pub fn drop_events(&self, build_context: &Ident) -> TokenStream2 {
        let mut code = TokenStream2::new();
        for child in &self.children {
            code.extend(child.drop_events(build_context));
        }
        let name = &self.name;
        code.extend(quote! {
            __gfx_ui_teardown_errors.record(self.#name.as_mut().drop_events(#build_context));
        });
        code
    }
    pub fn drop_animations(&self, build_context: &Ident) -> TokenStream2 {
        let mut code = TokenStream2::new();
        for child in &self.children {
            code.extend(child.drop_animations(build_context));
        }
        let name = &self.name;
        code.extend(quote! {
            __gfx_ui_teardown_errors.record(self.#name.as_mut().drop_animations(#build_context));
        });
        code
    }
    // One stack-only sibling projection for both paint and reverse hit order. Layers never
    // reorder the native tree, and a one-child/default monotonic group does no sorting.
    fn layered_children(
        children: &[&Self],
        reverse: bool,
        body: impl Fn(&Self) -> TokenStream2,
    ) -> TokenStream2 {
        if children.len() < 2 {
            return children.iter().map(|c| body(c)).collect();
        }
        let names: Vec<_> = children.iter().map(|c| &c.name).collect();
        let indices: Vec<_> = (0..children.len()).collect();
        let arms: Vec<_> = children
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let code = body(c);
                quote! {#i=>{#code}}
            })
            .collect();
        let traversal = if reverse {
            quote! {order.into_iter().rev()}
        } else {
            quote! {order}
        };
        quote! {{
            let layers=[#(self.#names.get_base().paint_layer()),*];
            let mut order=[#(#indices),*];
            if layers.windows(2).any(|p|p[0]>p[1]){order.sort_unstable_by_key(|&i|(layers[i],i));}
            for index in #traversal{match index{#(#arms,)* _=>unreachable!()}}
        }}
    }
    pub fn hit_test(&self, clip_region_expr: TokenStream2, rust_paths: &RustPaths) -> TokenStream2 {
        let name = &self.name;
        let hit_test_entry = &rust_paths.hit_test_entry;
        let clip_region_path = &rust_paths.clip_region;
        let ordered = self.ordered_children();
        let has_clip = self.field_info.ops.contains(&FieldOp::Clip);
        let own_clip = Ident::new(&format!("__gfx_children_clip_{name}"), Span::mixed_site());
        let clip_source = if self.children.is_empty() {
            quote! { None }
        } else if self.field_info.ops.contains(&FieldOp::Clip) {
            quote! { Some(self.#name.get_clip_region()?) }
        } else {
            quote! { self.#name.declared_children_clip()? }
        };
        let inherited = Ident::new(&format!("__gfx_inherited_clip_{name}"), Span::mixed_site());
        let child_clip = quote! {#own_clip.as_ref().or(#inherited)};
        let mut code = TokenStream2::new();
        for (child, _) in ordered.overlays.iter().rev() {
            let child_code = child.hit_test(child_clip.clone(), rust_paths);
            code.extend(quote! {if !child_hit && (#child_code)? {child_hit=true;}});
        }
        code.extend(Self::layered_children(&ordered.normal, true, |child| {
            let child_code = child.hit_test(child_clip.clone(), rust_paths);
            quote! {if !child_hit && (#child_code)?{child_hit=true;}}
        }));
        quote! {{
            if !self.#name.can_hit_test(result) {
                Ok(false)
            } else { result.with_pointer_events(self.#name.pointer_events(), |result| {
                let root_hit=self.#name.box_hit_test(pos)?;
                let #own_clip: Option<#clip_region_path> = #clip_source;
                let #inherited: Option<&#clip_region_path> = #clip_region_expr;
                let inherited_allows=#inherited.is_none_or(|clip|clip.region.contains_point(pos.0,pos.1));
                let own_allows=#own_clip.as_ref().is_none_or(|clip|clip.region.contains_point(pos.0,pos.1));
                let child_hit=if inherited_allows && own_allows && (!(#has_clip || #own_clip.is_some()) || root_hit) {
                    let mut child_hit=false;
                    #code
                    child_hit
                } else {false};
                if child_hit {
                    result.add_for_input(#hit_test_entry {target:self.#name.id(),position:pos,cursor:self.#name.get_base().get_cursor()},self.#name.get_base().is_enabled());
                    Ok(true)
                } else {
                    // A root widget can own private runtime/aliased children outside its box.
                    // Its own render runs before this field's external-child clip, so delegate
                    // with the inherited clip and let that widget enforce its private boundary.
                    self.#name.hit_test(result,pos,#inherited)
                }
            }) }
        }}
    }

    pub fn bind_interaction_transform(&self, transform: &Ident) -> TokenStream2 {
        let mut code = TokenStream2::new();
        let name = &self.name;
        code.extend(quote! {
            self.#name.as_mut().bind_interaction_transform(#transform);
        });
        for child in &self.children {
            code.extend(child.bind_interaction_transform(transform));
        }
        code
    }
    pub fn before_compute_layout(&self, ctx: &Ident, parent_visible: &Ident) -> TokenStream2 {
        let mut code = TokenStream2::new();
        let visible = Ident::new(&format!("visible_{}", self.name), Span::call_site());
        let name = &self.name;
        code.extend(quote! {
            let #visible = self.#name.before_compute_layout(#ctx, #parent_visible)?;
        });
        for child in &self.children {
            code.extend(child.before_compute_layout(ctx, &visible));
        }
        code
    }
    pub fn set_children(&self, build_ctx: &Ident) -> Vec<TokenStream2> {
        let mut no_self_code = Vec::new();

        // Build descendants before assigning this node's direct Taffy children.
        for child in &self.children {
            let no_self_child = child.set_children(build_ctx);
            no_self_code.extend(no_self_child);
        }

        let name = &self.name;

        let no_self_children = self
            .children
            .iter()
            .map(|child| {
                let child_name = &child.name;
                quote! { ret.#child_name.id() }
            })
            .collect::<Vec<_>>();

        let no_self = if no_self_children.is_empty() {
            TokenStream2::new()
        } else {
            quote! {
                // An aliased public root may already own private children. External composition
                // appends after them; replacing the list silently detached the owned layout nodes.
                {
                    let mut children = #build_ctx.tree.children(ret.#name.id())?;
                    children.extend([ #(#no_self_children),* ]);
                    #build_ctx.tree.set_children(ret.#name.id(), &children)?;
                }
            }
        };

        no_self_code.push(quote! {
            #no_self
        });
        no_self_code
    }
    pub fn after_compute_layout(
        &self,
        (bg_x, bg_y): (&TokenStream2, &TokenStream2),
        rust_paths: &RustPaths,
        var_names: &VarNames,
    ) -> TokenStream2 {
        let mut code = TokenStream2::new();
        let name = &self.name;
        let bg_x_ident = Ident::new(&format!("bg_x_{}", self.name), Span::call_site());
        let bg_y_ident = Ident::new(&format!("bg_y_{}", self.name), Span::call_site());
        let scene_info_path = &rust_paths.scene_info;
        let errors = &rust_paths.errors;

        let ctx = &var_names.scene_ctx;
        let reset_portal_clip = self.field_info.portal_z_index().is_some().then(|| {
            quote! { #ctx.reset_ancestor_clips(); }
        });
        code.extend(quote! {
            let #scene_info_path { x: #bg_x_ident, y: #bg_y_ident } = {
                let mut #ctx = #ctx.child_ctx((#bg_x, #bg_y));
                #reset_portal_clip
                self.#name.after_compute_layout(&mut #ctx)?
            };
        });
        let mut children = TokenStream2::new();
        for child in &self.children {
            children.extend(child.after_compute_layout(
                (&quote!(#bg_x_ident), &quote!(#bg_y_ident)),
                rust_paths,
                var_names,
            ));
        }
        if !self.children.is_empty() {
            let inherit_view_transform = self.field_info.ops.contains(&FieldOp::ViewTransform);
            let clip = if self.field_info.ops.contains(&FieldOp::Clip) {
                let clippable = &rust_paths.clippable;
                quote! { Some(#clippable::get_clip_region(self.#name.as_ref())?) }
            } else {
                quote! { self.#name.declared_children_clip()? }
            };
            code.extend(quote! {{
                let mut #ctx = #ctx.widget_child_ctx(self.#name.get_base(),
                    (#bg_x_ident, #bg_y_ident),
                    #inherit_view_transform,
                );
                #reset_portal_clip
                #ctx.with_child_clip((#clip).as_ref(), |#ctx| {
                    #children
                    #errors::Result::Ok(())
                })?;
            }});
        } else {
            code.extend(children);
        }
        code
    }
    pub fn render(&self, var_names: &VarNames) -> TokenStream2 {
        let mut code = TokenStream2::new();
        let name = &self.name;
        let ctx = &var_names.render_ctx;
        let has_clip = self.field_info.ops.contains(&FieldOp::Clip);
        let has_opacity = self.field_info.ops.contains(&FieldOp::Opacity);
        let ordered = self.ordered_children();

        // 子树绘制（不含 clip 容器自身）；`#[clip]` 时须先画容器背景再 push clip，否则背景不会画或被裁掉。
        let mut children_body = TokenStream2::new();
        children_body.extend(Self::layered_children(&ordered.normal, false, |child| {
            child.render(var_names)
        }));
        // Render overlays in ascending z_index order: lower z_index first, higher z_index on top.
        for (child, _) in &ordered.overlays {
            children_body.extend(child.render(var_names));
        }

        let mut body = if has_clip {
            quote! {
                self.#name.render(#ctx)?;
                if self.#name.begin_clip(#ctx).recording()? {
                    let children_result=(|| {
                        #children_body
                        std::ops::ControlFlow::Continue(())
                    })();
                    children_result.finish_scope(||self.#name.end_clip(#ctx))?;
                }
            }
        } else if !self.children.is_empty() {
            quote! {
                self.#name.render(#ctx)?;
                let declared_clip=self.#name.begin_declared_children_clip(#ctx).recording()?;
                if declared_clip!=Some(false) {
                    let children_result=(|| {
                        #children_body
                        std::ops::ControlFlow::Continue(())
                    })();
                    if declared_clip==Some(true) {
                        children_result.finish_scope(||self.#name.end_declared_children_clip(#ctx))?;
                    } else {children_result?;}
                }
            }
        } else {
            quote! { self.#name.render(#ctx)?; }
        };
        if has_opacity {
            body = quote! {
                if self.#name.begin_opacity(#ctx).recording()? {
                    let scoped_result=(|| {
                        #body
                        std::ops::ControlFlow::Continue(())
                    })();
                    scoped_result.finish_scope(||self.#name.end_opacity(#ctx))?;
                }
            };
        }
        code.extend(quote! {
            if !#ctx.should_defer_drag_preview(self.#name.id())
                && self.#name.get_base().has_subtree_presentation_area(self.#name.id()).recording()? {
                #ctx.with_pixel_snap_scope(self.#name.get_base().pixel_snap_scope_enabled(), |#ctx| {
                    if self.#name.begin_subtree_presentation(#ctx).recording()? {
                        let presentation_result=(|| {
                            #body
                            std::ops::ControlFlow::Continue(())
                        })();
                        presentation_result.finish_scope(||self.#name.end_subtree_presentation(#ctx))?;
                    }
                    std::ops::ControlFlow::Continue(())
                })?;
            }
        });
        code
    }

    pub fn render_drag_preview(
        &self,
        source: &Ident,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> TokenStream2 {
        let name = &self.name;
        let ctx = &var_names.render_ctx;
        let subtree = self.render(var_names);
        let subtree_portals = self.render_portals_body(var_names, rust_paths);
        let mut descendants = TokenStream2::new();
        for child in &self.children {
            let child_preview = child.render_drag_preview(source, var_names, rust_paths);
            descendants.extend(child_preview);
        }
        quote! {
            if self.#name.id() == #source {
                #subtree
                #subtree_portals
                return std::ops::ControlFlow::Continue(true);
            }
            if self.#name.render_drag_preview(#ctx, #source)? {
                return std::ops::ControlFlow::Continue(true);
            }
            #descendants
        }
    }

    pub fn render_drag_preview_companions(
        &self,
        source: &Ident,
        var_names: &VarNames,
    ) -> TokenStream2 {
        let name = &self.name;
        let ctx = &var_names.render_ctx;
        let mut descendants = TokenStream2::new();
        for child in &self.children {
            descendants.extend(child.render_drag_preview_companions(source, var_names));
        }
        quote! {
            self.#name.render_drag_preview_companions(#ctx, #source)?;
            #descendants
        }
    }
}

impl Parse for Node {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // 解析 bg / text / text2
        let name: Ident = input.parse()?;

        // 看后面有没有 {}
        let children = if input.peek(syn::token::Brace) {
            let content;
            braced!(content in input);

            let mut children = Vec::new();
            while !content.is_empty() {
                let child: Node = content.parse()?;
                children.push(child);

                // 可选逗号
                if content.peek(syn::Token![,]) {
                    content.parse::<syn::Token![,]>()?;
                }
            }
            children
        } else {
            Vec::new()
        };

        Ok(Node {
            name,
            children,
            field_info: (),
        })
    }
}

pub struct ComponentArgs<Info = ()> {
    pub hierarchy: Node<Info>,
    pub initialize: Option<Ident>,
    pub prepare: Option<Ident>,
    pub after_prepare: Option<Ident>,
    pub teardown_events: Option<Ident>,
}

impl<Info> ComponentArgs<Info> {
    pub fn root_field(&self) -> &Ident {
        &self.hierarchy.name
    }
    pub fn all_component_names(&self) -> Vec<Ident> {
        self.hierarchy.all_field_names()
    }
}

impl ComponentArgs<&FieldInfo> {
    pub fn drop(&self, build_context: &Ident) -> TokenStream2 {
        self.hierarchy.drop_children(build_context)
    }
    pub fn drop_events(&self, build_context: &Ident) -> TokenStream2 {
        self.hierarchy.drop_events(build_context)
    }
    pub fn drop_animations(&self, build_context: &Ident) -> TokenStream2 {
        self.hierarchy.drop_animations(build_context)
    }

    pub fn bind_interaction_transform(&self, transform: &Ident) -> TokenStream2 {
        self.hierarchy.bind_interaction_transform(transform)
    }
    pub fn before_compute_layout(&self, ctx: &Ident, parent_visible: &Ident) -> TokenStream2 {
        self.hierarchy.before_compute_layout(ctx, parent_visible)
    }
    pub fn hit_test(&self, rust_paths: &RustPaths) -> TokenStream2 {
        self.hierarchy.hit_test(
            quote! {
                clip_region
            },
            rust_paths,
        )
    }
    pub fn hit_test_portals(&self, rust_paths: &RustPaths) -> TokenStream2 {
        self.hierarchy.hit_test_portals(rust_paths)
    }
    pub fn after_compute_layout(
        &self,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> TokenStream2 {
        let bg_x = &var_names.bg_x;
        let bg_y = &var_names.bg_y;
        self.hierarchy.after_compute_layout(
            (&quote! { #bg_x }, &quote! { #bg_y }),
            rust_paths,
            var_names,
        )
    }
    pub fn render(&self, var_names: &VarNames) -> TokenStream2 {
        self.hierarchy.render(var_names)
    }
    pub fn render_portals(&self, var_names: &VarNames, rust_paths: &RustPaths) -> TokenStream2 {
        self.hierarchy.render_portals(var_names, rust_paths)
    }
    pub fn render_drag_preview(
        &self,
        source: &Ident,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> TokenStream2 {
        let capabilities = self.hierarchy.portal_capability_bindings(rust_paths);
        let body = self
            .hierarchy
            .render_drag_preview(source, var_names, rust_paths);
        quote! {
            #capabilities
            #body
        }
    }
    pub fn render_drag_preview_companions(
        &self,
        source: &Ident,
        var_names: &VarNames,
    ) -> TokenStream2 {
        self.hierarchy
            .render_drag_preview_companions(source, var_names)
    }
    pub fn set_children(&self, build_ctx: &Ident) -> TokenStream2 {
        let no_self_set_children = self.hierarchy.set_children(build_ctx);
        let mut no_self_set_children_code = TokenStream2::new();
        for code in no_self_set_children {
            no_self_set_children_code.extend(code);
        }
        no_self_set_children_code
    }
}

impl Parse for ComponentArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut hierarchy: Option<Node> = None;
        let mut initialize = None;
        let mut prepare = None;
        let mut after_prepare = None;
        let mut teardown_events = None;
        while !input.is_empty() {
            let name: Ident = input.parse()?;
            match name.to_string().as_str() {
                KeyWord::HIERARCHY => {
                    input.parse::<Token![:]>()?;
                    if hierarchy.replace(input.parse()?).is_some() {
                        return Err(Error::new_spanned(name, "duplicate `hierarchy`"));
                    }
                }
                "initialize" => {
                    input.parse::<Token![:]>()?;
                    if initialize.replace(input.parse()?).is_some() {
                        return Err(Error::new_spanned(name, "duplicate `initialize`"));
                    }
                }
                "prepare" => {
                    input.parse::<Token![:]>()?;
                    if prepare.replace(input.parse()?).is_some() {
                        return Err(Error::new_spanned(name, "duplicate `prepare`"));
                    }
                }
                "after_prepare" => {
                    input.parse::<Token![:]>()?;
                    if after_prepare.replace(input.parse()?).is_some() {
                        return Err(Error::new_spanned(name, "duplicate `after_prepare`"));
                    }
                }
                "teardown_events" => {
                    input.parse::<Token![:]>()?;
                    if teardown_events.replace(input.parse()?).is_some() {
                        return Err(Error::new_spanned(name, "duplicate `teardown_events`"));
                    }
                }
                _ => return Err(Error::new_spanned(name, "Unknown argument")),
            }

            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(ComponentArgs {
            hierarchy: hierarchy
                .ok_or_else(|| Error::new(input.span(), "missing `hierarchy: ...`"))?,
            initialize,
            prepare,
            after_prepare,
            teardown_events,
        })
    }
}
