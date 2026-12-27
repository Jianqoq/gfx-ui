use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::Ident;

use super::Node;
use crate::{
    component::FieldInfo,
    variables::{RustPaths, VarNames},
};

impl Node<&FieldInfo> {
    fn own_portal_capability(&self, rust_paths: &RustPaths) -> TokenStream2 {
        let field = self.field_info;
        let ty = &field.ty;
        let widget = &rust_paths.widget;
        quote! { <#ty as #widget>::HAS_PORTALS }
    }

    fn portal_capability_ident(&self) -> Ident {
        format_ident!("__gfx_ui_portal_capability_{}", self.name)
    }

    pub(super) fn portal_capability_bindings(&self, rust_paths: &RustPaths) -> TokenStream2 {
        let mut bindings = TokenStream2::new();
        for child in &self.children {
            bindings.extend(child.portal_capability_bindings(rust_paths));
        }

        let capability = self.portal_capability_ident();
        let own = self.own_portal_capability(rust_paths);
        let direct = self.field_info.portal_z_index().is_some();
        let children = self
            .children
            .iter()
            .map(Node::portal_capability_ident)
            .collect::<Vec<_>>();
        bindings.extend(quote! {
            let #capability = #direct || #own #( || #children )*;
        });
        bindings
    }

    /// Generate the root-only portal hit-test pass in reverse painter order.
    pub(super) fn hit_test_portals(&self, rust_paths: &RustPaths) -> TokenStream2 {
        let capabilities = self.portal_capability_bindings(rust_paths);
        let body = self.hit_test_portals_body(rust_paths);
        quote! {{
            #capabilities
            #body
        }}
    }

    fn hit_test_portals_body(&self, rust_paths: &RustPaths) -> TokenStream2 {
        let name = &self.name;
        let hit_test_entry = &rust_paths.hit_test_entry;
        let pointer_events = &rust_paths.pointer_events;
        let own_capability = self.own_portal_capability(rust_paths);
        let subtree_capability = self.portal_capability_ident();
        let ordered = self.ordered_children();
        let mut descendants = TokenStream2::new();

        // A nested portal is painted after its owning portal surface, so it is tested first.
        for (child, _) in ordered.portals.iter().rev() {
            let nested = child.hit_test_portals_body(rust_paths);
            let surface = child.hit_test(quote! { None }, rust_paths);
            let field = &child.name;
            descendants.extend(quote! {
                if !portal_hit && (#nested)? {
                    portal_hit = true;
                }
                if !portal_hit && result.with_pointer_events(#pointer_events::Auto,
                    |result| result.with_portal_foreground(self.#field.id(), |result| { #surface }))? {
                    portal_hit = true;
                }
            });
        }
        for (child, _) in ordered.overlays.iter().rev() {
            let child_code = child.hit_test_portals_body(rust_paths);
            descendants.extend(quote! {
                if !portal_hit && (#child_code)? {
                    portal_hit = true;
                }
            });
        }
        for child in ordered.normal.iter().rev() {
            let child_code = child.hit_test_portals_body(rust_paths);
            descendants.extend(quote! {
                if !portal_hit && (#child_code)? {
                    portal_hit = true;
                }
            });
        }

        quote! {{
            if !(#subtree_capability)
                || result.ignores_subtree(self.#name.id())
                || !self.#name.is_visible()
            {
                Ok(false)
            } else {
                let mut portal_hit = false;
                #descendants
                if portal_hit {
                    result.add(#hit_test_entry {
                        target: self.#name.id(),
                        position: pos,
                        cursor: self.#name.get_base().get_cursor(),
                    });
                    Ok(true)
                } else if #own_capability {
                    self.#name.hit_test_portals(result, pos)
                } else {
                    Ok(false)
                }
            }
        }}
    }

    /// Generate the root-only portal render pass in painter order.
    pub(super) fn render_portals(
        &self,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> TokenStream2 {
        let capabilities = self.portal_capability_bindings(rust_paths);
        let body = self.render_portals_body(var_names, rust_paths);
        quote! {
            #capabilities
            #body
        }
    }

    pub(super) fn render_portals_body(
        &self,
        var_names: &VarNames,
        rust_paths: &RustPaths,
    ) -> TokenStream2 {
        let name = &self.name;
        let ctx = &var_names.render_ctx;
        let own_capability = self.own_portal_capability(rust_paths);
        let subtree_capability = self.portal_capability_ident();
        let ordered = self.ordered_children();
        let mut body = quote! {
            if #own_capability {
                self.#name.render_portals(#ctx)?;
            }
        };

        // Descendant portals stay at their logical painter position. Portals owned directly by
        // this node are painted afterwards, ordered by their local portal z-index.
        for child in ordered.normal {
            body.extend(child.render_portals_body(var_names, rust_paths));
        }
        for (child, _) in ordered.overlays {
            body.extend(child.render_portals_body(var_names, rust_paths));
        }
        for (child, _) in ordered.portals {
            let field = &child.name;
            let surface = child.render(var_names, rust_paths);
            body.extend(quote! {
                #ctx.with_portal_foreground(self.#field.id(), |#ctx| {
                    #surface
                    std::ops::ControlFlow::Continue(())
                })?;
            });
            body.extend(child.render_portals_body(var_names, rust_paths));
        }
        let name = &self.name;
        quote! {
            if (#subtree_capability) && !#ctx.should_defer_drag_preview(self.#name.id()) {
                #body
            }
        }
    }
}
