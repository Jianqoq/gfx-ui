//! Shared presentation order for siblings whose Rust ownership crosses generated root aliases.
//! The committed native child list is authoritative; neither layers nor aliases mutate it.
use std::{cell::RefCell, rc::Rc};

use rustc_hash::FxHashMap;

use super::Widget;
use crate::build::{RecordingResultExt, RecordingScopeExt};
use crate::{
    core::{RenderCtx, id::ElementId},
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    interaction::spatial_index::ClipRegion,
    layout::{LayoutTree, LayoutTreeScope},
    rendering::recording::Recording,
};

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootPeer {
    pub id: ElementId,
    pub layer: i32,
    pub overlay: Option<i32>,
}
impl RootPeer {
    fn key(self, ordinal: usize) -> (bool, i32, usize) {
        (
            self.overlay.is_some(),
            self.overlay.unwrap_or(self.layer),
            ordinal,
        )
    }
}

/// Static providers keep concrete widgets and callbacks on the stack, without erasing widgets.
#[doc(hidden)]
pub trait RootPeers {
    fn len(&self) -> usize;
    fn peer(&self, index: usize) -> RootPeer;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
#[doc(hidden)]
pub trait RenderRootPeers: RootPeers {
    fn render_peer(&mut self, index: usize, ctx: &mut RenderCtx<'_>) -> Recording;
}
#[doc(hidden)]
pub trait HitRootPeers: RootPeers {
    fn hit_peer(
        &self,
        index: usize,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool>;
}
#[doc(hidden)]
pub struct RenderPeers<F, const N: usize> {
    pub peers: [RootPeer; N],
    pub visit: F,
}
#[doc(hidden)]
pub struct HitPeers<F, const N: usize> {
    pub peers: [RootPeer; N],
    pub visit: F,
}

macro_rules! metadata {
    ($name:ident) => {
        impl<F, const N: usize> RootPeers for $name<F, N> {
            fn len(&self) -> usize {
                N
            }
            fn peer(&self, index: usize) -> RootPeer {
                self.peers[index]
            }
        }
    };
}
metadata!(RenderPeers);
metadata!(HitPeers);
impl<F, const N: usize> RenderRootPeers for RenderPeers<F, N>
where
    F: FnMut(usize, &mut RenderCtx<'_>) -> Recording,
{
    fn render_peer(&mut self, index: usize, ctx: &mut RenderCtx<'_>) -> Recording {
        (self.visit)(index, ctx)
    }
}
impl<F, const N: usize> HitRootPeers for HitPeers<F, N>
where
    F: Fn(
        usize,
        &mut BoxHitTestResult,
        (f32, f32),
        Option<&ClipRegion>,
    ) -> crate::errors::Result<bool>,
{
    fn hit_peer(
        &self,
        index: usize,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        (self.visit)(index, result, pos, clip)
    }
}
impl<F, const N: usize> RenderPeers<F, N>
where
    Self: RenderRootPeers,
{
    pub fn render_local(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let mut order = std::array::from_fn::<_, N, _>(|i| i);
        sort_local(self, &mut order);
        for i in order {
            self.render_peer(i, ctx)?;
        }
        Recording::Continue(())
    }
}
impl<F, const N: usize> HitPeers<F, N>
where
    Self: HitRootPeers,
{
    pub fn hit_local(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        let mut order = std::array::from_fn::<_, N, _>(|i| i);
        sort_local(self, &mut order);
        for i in order.into_iter().rev() {
            if self.hit_peer(i, result, pos, clip)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
fn sort_local(peers: &impl RootPeers, order: &mut [usize]) {
    if order
        .windows(2)
        .any(|w| peers.peer(w[0]).key(w[0]) > peers.peer(w[1]).key(w[1]))
    {
        order.sort_unstable_by_key(|&i| peers.peer(i).key(i));
    }
}
impl<P: RootPeers + ?Sized> RootPeers for &P {
    fn len(&self) -> usize {
        (**self).len()
    }
    fn peer(&self, i: usize) -> RootPeer {
        (**self).peer(i)
    }
}
impl<P: RootPeers + ?Sized> RootPeers for &mut P {
    fn len(&self) -> usize {
        (**self).len()
    }
    fn peer(&self, i: usize) -> RootPeer {
        (**self).peer(i)
    }
}
impl<P: RenderRootPeers + ?Sized> RenderRootPeers for &mut P {
    fn render_peer(&mut self, i: usize, ctx: &mut RenderCtx<'_>) -> Recording {
        (**self).render_peer(i, ctx)
    }
}
impl<P: HitRootPeers + ?Sized> HitRootPeers for &P {
    fn hit_peer(
        &self,
        i: usize,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        (**self).hit_peer(i, result, pos, clip)
    }
}
#[doc(hidden)]
pub struct JoinedPeers<A, B> {
    pub own: A,
    pub extra: B,
}
impl<A: RootPeers, B: RootPeers> RootPeers for JoinedPeers<A, B> {
    fn len(&self) -> usize {
        self.own.len() + self.extra.len()
    }
    fn peer(&self, i: usize) -> RootPeer {
        if i < self.own.len() {
            self.own.peer(i)
        } else {
            self.extra.peer(i - self.own.len())
        }
    }
}
impl<A: RenderRootPeers, B: RenderRootPeers> RenderRootPeers for JoinedPeers<A, B> {
    fn render_peer(&mut self, i: usize, ctx: &mut RenderCtx<'_>) -> Recording {
        if i < self.own.len() {
            self.own.render_peer(i, ctx)
        } else {
            self.extra.render_peer(i - self.own.len(), ctx)
        }
    }
}
impl<A: HitRootPeers, B: HitRootPeers> HitRootPeers for JoinedPeers<A, B> {
    fn hit_peer(
        &self,
        i: usize,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if i < self.own.len() {
            self.own.hit_peer(i, result, pos, clip)
        } else {
            self.extra.hit_peer(i - self.own.len(), result, pos, clip)
        }
    }
}

/// Allocated only for an actual root-alias composition, never for ordinary primitive-root nodes.
#[doc(hidden)]
#[derive(Default)]
pub struct RootPeerOrders(RefCell<Option<Box<RootPeerEntries>>>);
#[derive(Default)]
struct RootPeerEntries {
    orders: Vec<(ElementId, Rc<RootPeerOrder>)>,
}
#[doc(hidden)]
#[derive(Default)]
pub struct RootPeerOrder(RefCell<Order>);
#[derive(Default)]
struct Order {
    scope: Option<LayoutTreeScope>,
    generation: u64,
    source: Vec<ElementId>,
    ordinals: FxHashMap<ElementId, usize>,
    peers: Vec<RootPeer>,
    permutation: Option<Rc<[usize]>>,
}
impl RootPeerOrders {
    pub fn refresh(&self, tree: &LayoutTree, id: ElementId) -> crate::errors::Result<()> {
        let order = {
            let mut entries = self.0.borrow_mut();
            let entries = &mut entries.get_or_insert_with(Default::default).orders;
            if let Some((_, order)) = entries.iter().find(|(key, _)| *key == id) {
                order.clone()
            } else {
                let order = Rc::new(RootPeerOrder::default());
                entries.push((id, order.clone()));
                order
            }
        };
        let mut order = order.0.borrow_mut();
        if order.scope.as_ref() == Some(tree.scope())
            && order.generation == tree.structure_generation()
        {
            return Ok(());
        }
        let node = tree.node(id)?;
        if order.scope.as_ref() != Some(tree.scope())
            || !node.child_ids().eq(order.source.iter().copied())
        {
            order.source.clear();
            order.source.extend(node.child_ids());
            order.ordinals = order
                .source
                .iter()
                .copied()
                .enumerate()
                .map(|(i, id)| (id, i))
                .collect();
            order.peers.clear();
            order.permutation = None;
        }
        order.scope = Some(tree.scope().clone());
        order.generation = tree.structure_generation();
        Ok(())
    }
    pub fn get(&self, id: ElementId) -> crate::errors::Result<Rc<RootPeerOrder>> {
        self.0
            .borrow()
            .as_ref()
            .and_then(|entries| {
                entries
                    .orders
                    .iter()
                    .find(|(key, _)| *key == id)
                    .map(|(_, order)| order.clone())
            })
            .ok_or_else(|| anyhow::anyhow!("root peer order was not prepared for {id:?}").into())
    }
}
impl RootPeerOrder {
    fn projection(&self, peers: &impl RootPeers) -> crate::errors::Result<Option<Rc<[usize]>>> {
        let mut order = self.0.borrow_mut();
        if peers.len() == order.peers.len()
            && (0..peers.len()).all(|i| peers.peer(i) == order.peers[i])
        {
            return Ok(order.permutation.clone());
        }
        for i in 0..peers.len() {
            if !order.ordinals.contains_key(&peers.peer(i).id) {
                return Err(anyhow::anyhow!(
                    "root peer {:?} is absent from its committed sibling list",
                    peers.peer(i).id
                )
                .into());
            }
        }
        let key = |i: usize| {
            let peer = peers.peer(i);
            peer.key(order.ordinals[&peer.id])
        };
        let permutation = if (1..peers.len()).any(|i| key(i - 1) > key(i)) {
            let mut indices: Vec<_> = (0..peers.len()).collect();
            indices.sort_unstable_by_key(|&i| key(i));
            Some(Rc::from(indices))
        } else {
            None
        };
        order.peers.clear();
        order.peers.extend((0..peers.len()).map(|i| peers.peer(i)));
        order.permutation = permutation.clone();
        Ok(permutation)
    }
    pub fn render(&self, peers: &mut impl RenderRootPeers, ctx: &mut RenderCtx<'_>) -> Recording {
        let projection = self.projection(peers).recording()?;

        for i in 0..peers.len() {
            peers.render_peer(projection.as_ref().map_or(i, |order| order[i]), ctx)?;
        }
        Recording::Continue(())
    }
    pub fn hit(
        &self,
        peers: &impl HitRootPeers,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        let projection = self.projection(peers)?;
        for i in (0..peers.len()).rev() {
            if peers.hit_peer(
                projection.as_ref().map_or(i, |order| order[i]),
                result,
                pos,
                clip,
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Manual widgets and explicit presentation groups stay atomic. Only generated transparent
/// root aliases join their native direct children with caller-owned siblings.
#[doc(hidden)]
pub fn render_opaque<W: Widget + ?Sized>(
    widget: &mut W,
    ctx: &mut RenderCtx<'_>,
    peers: &mut impl RenderRootPeers,
    order: &RootPeerOrder,
) -> Recording {
    widget.render(ctx)?;
    if peers.len() == 0 {
        return Recording::Continue(());
    }
    let anchor = peers.peer(0).id;
    let clip = ctx
        .with_declared_clip_anchor(anchor, |ctx| widget.begin_declared_children_clip(ctx))
        .recording()?;
    if clip != Some(false) {
        let result = order.render(peers, ctx);
        if clip == Some(true) {
            result.finish_scope(|| {
                ctx.with_declared_clip_anchor(anchor, |ctx| widget.end_declared_children_clip(ctx))
            })?;
        } else {
            result?;
        }
    }
    Recording::Continue(())
}
#[doc(hidden)]
pub fn hit_opaque<W: Widget + crate::layout::StyleExt + ?Sized>(
    widget: &W,
    peers: &impl HitRootPeers,
    order: &RootPeerOrder,
    result: &mut BoxHitTestResult,
    pos: (f32, f32),
    inherited: Option<&ClipRegion>,
) -> crate::errors::Result<bool> {
    if !widget.can_hit_test(result) {
        return Ok(false);
    }
    result.with_pointer_events(widget.pointer_events(), |result| {
        let own = widget.declared_children_clip()?;
        let allows = inherited.is_none_or(|clip| clip.region.contains_point(pos.0, pos.1))
            && own
                .as_ref()
                .is_none_or(|clip| clip.region.contains_point(pos.0, pos.1))
            && (own.is_none() || widget.box_hit_test(pos)?);
        if allows && order.hit(peers, result, pos, own.as_ref().or(inherited))? {
            result.add_for_input(
                HitTestEntry {
                    target: widget.id(),
                    position: pos,
                    cursor: widget.get_base().get_cursor(),
                },
                widget.get_base().is_enabled(),
            );
            Ok(true)
        } else {
            widget.hit_test(result, pos, inherited)
        }
    })
}

#[cfg(test)]
mod root_order_cache_tests {
    use super::*;
    use crate::{elements::Rect, testing::with_build_context};
    #[test]
    fn unchanged_siblings_reuse_projection_after_an_unrelated_topology_commit() {
        with_build_context(|ctx| {
            let root = Rect::build(ctx).unwrap();
            let a = Rect::build(ctx).unwrap();
            let b = Rect::build(ctx).unwrap();
            ctx.tree.set_children(root.id(), &[b.id(), a.id()]).unwrap();
            let cache = RootPeerOrders::default();
            cache.refresh(ctx.tree, root.id()).unwrap();
            let order = cache.get(root.id()).unwrap();
            let peers = HitPeers {
                peers: [
                    RootPeer {
                        id: a.id(),
                        layer: 0,
                        overlay: None,
                    },
                    RootPeer {
                        id: b.id(),
                        layer: 0,
                        overlay: None,
                    },
                ],
                visit: |_: usize,
                        _: &mut BoxHitTestResult,
                        _: (f32, f32),
                        _: Option<&ClipRegion>| {
                    Ok::<_, crate::errors::AppError>(false)
                },
            };
            let first = order.projection(&peers).unwrap().unwrap();
            assert_eq!(&*first, &[1, 0]);
            let _unrelated = Rect::build(ctx).unwrap();
            cache.refresh(ctx.tree, root.id()).unwrap();
            let next = order.projection(&peers).unwrap().unwrap();
            assert!(
                Rc::ptr_eq(&first, &next),
                "unrelated layout must not allocate or sort this sibling set"
            );
            ctx.tree.set_children(root.id(), &[a.id(), b.id()]).unwrap();
            cache.refresh(ctx.tree, root.id()).unwrap();
            assert!(order.projection(&peers).unwrap().is_none());
        });
    }
    #[test]
    fn a_peer_outside_the_committed_native_sibling_set_is_an_error() {
        with_build_context(|ctx| {
            let root = Rect::build(ctx).unwrap();
            let unrelated = Rect::build(ctx).unwrap();
            let cache = RootPeerOrders::default();
            cache.refresh(ctx.tree, root.id()).unwrap();
            let peers = HitPeers {
                peers: [RootPeer {
                    id: unrelated.id(),
                    layer: 0,
                    overlay: None,
                }],
                visit: |_: usize,
                        _: &mut BoxHitTestResult,
                        _: (f32, f32),
                        _: Option<&ClipRegion>| {
                    Ok::<_, crate::errors::AppError>(false)
                },
            };
            let error = cache
                .get(root.id())
                .unwrap()
                .projection(&peers)
                .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("absent from its committed sibling list")
            );
        });
    }
}
