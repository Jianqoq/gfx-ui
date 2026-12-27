//! Generated root aliases cooperate through concrete, stack-borrowed sibling providers.
//! Each descendant body is emitted once, including conditional clip/projection paths.
use super::Node;
use crate::{
    RustPaths,
    component::{FieldInfo, FieldOp},
    variables::VarNames,
};
use proc_macro2::{Ident, TokenStream};
use quote::quote;

type Access<'a> = dyn Fn(&Ident) -> TokenStream + 'a;

impl Node<&FieldInfo> {
    fn peer_children(&self) -> Vec<&Self> {
        self.children
            .iter()
            .filter(|child| child.field_info.portal_z_index().is_none())
            .collect()
    }
    fn provider(
        &self,
        render: bool,
        access: &Access<'_>,
        cache: &TokenStream,
        vars: &VarNames,
        paths: &RustPaths,
    ) -> TokenStream {
        let build = &paths.build;
        let children = self.peer_children();
        let metadata:Vec<_>=children.iter().map(|child| {
            let child_field=access(&child.name);
            let overlay=match child.field_info.overlay_z_index() {
                Some(z)=>quote!{Some(#z)},None=>quote!{None}
            };
            quote!{#build::RootPeer{id:#child_field.id(),layer:#child_field.get_base().paint_layer(),overlay:#overlay}}
        }).collect();
        let arms: Vec<_> = children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let body = if render {
                    child.render_access(vars, paths, access, cache)
                } else {
                    child.hit_access(quote! {clip_region}, vars, paths, access, cache)
                };
                if render {
                    quote! {#index=>{#body std::ops::ControlFlow::Continue(())}}
                } else {
                    quote! {#index=>#body}
                }
            })
            .collect();
        let ctx = &vars.render_ctx;
        let render_path = &paths.render;
        let hit_result = &paths.box_hit_test_result;
        let clip = &paths.clip_region;
        let errors = &paths.errors;
        if render {
            quote! {
                let mut __gfx_peers=#build::RenderPeers{
                    peers:[#(#metadata),*],
                    visit:|index:usize,#ctx:&mut #render_path|->#build::Recording{
                        match index {#(#arms,)* _=>unreachable!()}
                    }
                };
            }
        } else {
            quote! {
                let __gfx_peers=#build::HitPeers{
                    peers:[#(#metadata),*],
                    visit:|index:usize,result:&mut #hit_result,pos:(f32,f32),clip_region:Option<&#clip>|->#errors::Result<bool>{
                        match index {#(#arms,)* _=>unreachable!()}
                    }
                };
            }
        }
    }
    fn wrap_render(&self, body: TokenStream, vars: &VarNames) -> TokenStream {
        let ctx = &vars.render_ctx;
        let body = if self.field_info.ops.contains(&FieldOp::Opacity) {
            quote! {
                if __gfx_root.begin_opacity(#ctx).recording()? {
                    let scoped=(||{#body std::ops::ControlFlow::Continue(())})();
                    scoped.finish_scope(||__gfx_root.end_opacity(#ctx))?;
                }
            }
        } else {
            body
        };
        quote! {
            if !#ctx.should_defer_drag_preview(__gfx_root.id())
                && __gfx_root.get_base().has_subtree_presentation_area(__gfx_root.id()).recording()? {
                #ctx.with_foreground_widget(__gfx_root.id(),__gfx_root.get_base().scoped_foreground(),|#ctx|{
                    #ctx.with_pixel_snap_scope(__gfx_root.get_base().pixel_snap_scope_enabled(),|#ctx|{
                        if __gfx_root.begin_subtree_presentation(#ctx).recording()? {
                            let scoped=#ctx.with_isolated_foreground(__gfx_root.id(), __gfx_root.isolates_foreground(), |#ctx| {
                                #body
                                std::ops::ControlFlow::Continue(())
                            });
                            scoped.finish_scope(||__gfx_root.end_subtree_presentation(#ctx))?;
                        }
                        std::ops::ControlFlow::Continue(())
                    })
                })?;
            }
        }
    }
    pub(super) fn render_access(
        &self,
        vars: &VarNames,
        paths: &RustPaths,
        access: &Access<'_>,
        cache: &TokenStream,
    ) -> TokenStream {
        let field = access(&self.name);
        let root_ty = &self.field_info.ty;
        let widget = &paths.widget;
        let ctx = &vars.render_ctx;
        let provider = self.provider(true, access, &quote! {__gfx_orders}, vars, paths);
        let clip = self.field_info.ops.contains(&FieldOp::Clip);
        let has_children = !self.peer_children().is_empty();
        let ordinary = if clip {
            quote! {
                __gfx_root.render(#ctx)?;
                if __gfx_root.begin_clip(#ctx).recording()? {
                    let result=#ctx.with_declared_clip_foreground(__gfx_root.id(), |#ctx| {
                        __gfx_peers.render_local(#ctx)
                    });
                    result.finish_scope(||__gfx_root.end_clip(#ctx))?;
                }
            }
        } else if has_children {
            quote! {
                __gfx_root.render(#ctx)?;
                let anchor=__gfx_peers.peers[0].id;
                let clip=#ctx.with_declared_clip_anchor(anchor, |#ctx| {
                    __gfx_root.begin_declared_children_clip(#ctx)
                }).recording()?;
                if clip!=Some(false) {
                    if clip==Some(true) {
                        #ctx.with_declared_clip_foreground(__gfx_root.id(), |#ctx| {
                            __gfx_peers.render_local(#ctx)
                        }).finish_scope(||#ctx.with_declared_clip_anchor(anchor, |#ctx| {
                            __gfx_root.end_declared_children_clip(#ctx)
                        }))?;
                    } else {__gfx_peers.render_local(#ctx)?;}
                }
            }
        } else {
            quote! {__gfx_root.render(#ctx)?;}
        };
        let body = if has_children && !clip {
            quote! {
                if <#root_ty as #widget>::ROOT_PEERS && __gfx_root.declared_children_clip().recording()?.is_none() {
                    let order=__gfx_orders.get(__gfx_root.id()).recording()?;
                    __gfx_root.render_root_peers(#ctx,&mut __gfx_peers,&order)?;
                } else {#ordinary}
            }
        } else {
            ordinary
        };
        let wrapped = self.wrap_render(body, vars);
        quote! {{
            let __gfx_orders=#cache;
            let __gfx_root=(#field).as_mut();
            #provider
            #wrapped
        }}
    }
    pub(crate) fn hit_access(
        &self,
        inherited: TokenStream,
        vars: &VarNames,
        paths: &RustPaths,
        access: &Access<'_>,
        cache: &TokenStream,
    ) -> TokenStream {
        let field = access(&self.name);
        let root_ty = &self.field_info.ty;
        let widget = &paths.widget;
        let hit_entry = &paths.hit_test_entry;
        let clip_path = &paths.clip_region;
        let provider = self.provider(false, access, &quote! {__gfx_orders}, vars, paths);
        let clip = self.field_info.ops.contains(&FieldOp::Clip);
        let has_children = !self.peer_children().is_empty();
        let clip_source = if !has_children {
            quote! {None}
        } else if clip {
            quote! {Some(__gfx_root.get_clip_region()?)}
        } else {
            quote! {__gfx_root.declared_children_clip()?}
        };
        let ordinary = quote! {
            if !__gfx_root.can_hit_test(result) {Ok(false)}
            else {result.with_pointer_events(__gfx_root.pointer_events(),|result|{
                let own_clip:Option<#clip_path>=#clip_source;
                let inherited:Option<&#clip_path>=#inherited;
                let allows=inherited.is_none_or(|clip|clip.region.contains_point(pos.0,pos.1))
                    && own_clip.as_ref().is_none_or(|clip|clip.region.contains_point(pos.0,pos.1))
                    && (!(#clip || own_clip.is_some()) || __gfx_root.box_hit_test(pos)?);
                let child_hit = if !allows {
                    false
                } else if own_clip.is_some() {
                    result.with_declared_clip_foreground(__gfx_root.id(), |result| {
                        __gfx_peers.hit_local(result,pos,own_clip.as_ref().or(inherited))
                    })?
                } else {
                    __gfx_peers.hit_local(result,pos,inherited)?
                };
                if child_hit {
                    result.add_for_input(#hit_entry{target:__gfx_root.id(),position:pos,cursor:__gfx_root.get_base().get_cursor()},__gfx_root.get_base().is_enabled());
                    Ok(true)
                } else {__gfx_root.hit_presented(result,pos,inherited)}
            })}
        };
        let body = if has_children && !clip {
            quote! {
                if <#root_ty as #widget>::ROOT_PEERS && __gfx_root.declared_children_clip()?.is_none() {
                    let order=__gfx_orders.get(__gfx_root.id())?;
                    __gfx_root.hit_root_peers(&__gfx_peers,&order,result,pos,#inherited)
                } else {#ordinary}
            }
        } else {
            ordinary
        };
        quote! {{
            let __gfx_orders=#cache;
            let __gfx_root=(#field).as_ref();
            #provider
            result.with_foreground_widget(__gfx_root.id(), |result| {
                result.with_effect_foreground(__gfx_root.id(), |result| { #body })
            })
        }}
    }
    pub(crate) fn refresh_peer_orders(&self, vars: &VarNames, paths: &RustPaths) -> TokenStream {
        let mut code = TokenStream::new();
        let ctx = &vars.scene_ctx;
        let root = &self.name;
        let ty = &self.field_info.ty;
        let widget = &paths.widget;
        if !self.peer_children().is_empty() && !self.field_info.ops.contains(&FieldOp::Clip) {
            code.extend(quote! {
                if <#ty as #widget>::ROOT_PEERS {
                    self.__gfx_ui_root_peer_orders.refresh(#ctx.tree,self.#root.id())?;
                }
            });
        }
        for child in &self.children {
            code.extend(child.refresh_peer_orders(vars, paths));
        }
        code
    }
    pub(crate) fn root_peer_methods(&self, vars: &VarNames, paths: &RustPaths) -> TokenStream {
        let build = &paths.build;
        let widget = &paths.widget;
        let ty = &self.field_info.ty;
        if self
            .field_info
            .ops
            .iter()
            .any(|op| matches!(op, FieldOp::Clip | FieldOp::Opacity))
        {
            return TokenStream::new();
        }
        let root = &self.name;
        let own = !self.peer_children().is_empty();
        let ctx = &vars.render_ctx;
        let render_path = &paths.render;
        let hit_result = &paths.box_hit_test_result;
        let clip = &paths.clip_region;
        let errors = &paths.errors;
        let clippable = &paths.clippable;
        let opacity = &paths.opacity;
        let access = |name: &Ident| quote! {self.#name};
        let cache = quote! {__gfx_orders};
        let render_provider = self.provider(true, &access, &cache, vars, paths);
        let hit_provider = self.provider(false, &access, &cache, vars, paths);
        let render_body = self.wrap_render(
            quote! {
                let mut joined=#build::JoinedPeers{own:__gfx_peers,extra:peers};
                __gfx_root.render_root_peers(#ctx,&mut joined,order)?;
            },
            vars,
        );
        quote! {
            const ROOT_PEERS:bool=#own || <#ty as #widget>::ROOT_PEERS;
            fn render_root_peers<__GfxPeers:#build::RenderRootPeers>(&mut self,#ctx:&mut #render_path,peers:&mut __GfxPeers,order:&#build::RootPeerOrder)->#build::Recording {
                use #build::{RecordingResultExt as _,RecordingScopeExt as _};
                use #clippable as _;
                use #opacity as _;
                if self.#root.declared_children_clip().recording()?.is_some() {
                    return #build::render_opaque(self,#ctx,peers,order);
                }
                let __gfx_orders=&self.__gfx_ui_root_peer_orders;
                let __gfx_root=self.#root.as_mut();
                #render_provider
                #render_body
                std::ops::ControlFlow::Continue(())
            }
            fn hit_root_peers<__GfxPeers:#build::HitRootPeers>(&self,peers:&__GfxPeers,order:&#build::RootPeerOrder,result:&mut #hit_result,pos:(f32,f32),clip_region:Option<&#clip>)->#errors::Result<bool> {
                use #clippable as _;
                if self.#root.declared_children_clip()?.is_some() {
                    return #build::hit_opaque(self,peers,order,result,pos,clip_region);
                }
                let __gfx_orders=&self.__gfx_ui_root_peer_orders;
                let __gfx_root=self.#root.as_ref();
                #hit_provider
                let joined=#build::JoinedPeers{own:__gfx_peers,extra:peers};
                if !__gfx_root.can_hit_test(result) {Ok(false)}
                else {result.with_pointer_events(__gfx_root.pointer_events(),|result|{
                    __gfx_root.hit_root_peers(&joined,order,result,pos,clip_region)
                })}
            }
        }
    }
}
