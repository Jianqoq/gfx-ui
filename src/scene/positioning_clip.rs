use std::{
    cell::{Ref, RefCell},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::LayoutTree,
    rendering::backend::{RetainedLayerDescriptor, kurbo::Affine},
};

/// Physical geometry of one CSS overflow boundary, separate from its membership in a subtree.
pub(crate) struct OverflowMask {
    pub owner: ElementId,
    pub region: ClipRegion,
    pub key: [u32; 18],
    pub has_hit_area: bool,
    paint: RefCell<OverflowPaint>,
}

pub(crate) struct OverflowPaint {
    pub descriptor: Option<RetainedLayerDescriptor>,
    pub revision: u64,
    key: [u32; 18],
    transform: Affine,
}

impl OverflowPaint {
    fn new(key: [u32; 18], transform: Affine, descriptor: Option<RetainedLayerDescriptor>) -> Self {
        // Adjacent draws can share a layer only while its painted geometry agrees.
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        Self {
            descriptor,
            revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            key,
            transform,
        }
    }
}

impl OverflowMask {
    pub(crate) fn new(
        owner: ElementId,
        region: ClipRegion,
        has_hit_area: bool,
        descriptor: Option<RetainedLayerDescriptor>,
        key: [u32; 18],
    ) -> Self {
        let paint = RefCell::new(OverflowPaint::new(key, region.region.transform, descriptor));
        Self {
            owner,
            region,
            key,
            has_hit_area,
            paint,
        }
    }

    pub(crate) fn paint(&self) -> Ref<'_, OverflowPaint> {
        self.paint.borrow()
    }

    pub(crate) fn update_paint(
        &self,
        key: [u32; 18],
        transform: Affine,
        has_area: bool,
        descriptor: impl FnOnce() -> RetainedLayerDescriptor,
    ) {
        let mut paint = self.paint.borrow_mut();
        if paint.key != key
            || paint.transform != transform
            || paint.descriptor.is_some() != has_area
        {
            *paint = OverflowPaint::new(key, transform, has_area.then(descriptor));
        }
    }
}

/// A shared nearest-to-farthest chain. Most descendants borrow the same chain; each eligible
/// declaration adds one node, and a positioned child can discard intervening ancestors.
pub(crate) struct PositioningClips {
    pub mask: Rc<OverflowMask>,
    pub outer: Option<Rc<Self>>,
}

impl PositioningClips {
    pub(crate) fn child(
        owner: ElementId,
        effective: Option<&Rc<Self>>,
        tree: &LayoutTree,
    ) -> Option<Rc<Self>> {
        let active = effective?;
        let Ok(node) = tree.node(owner) else {
            return None;
        };
        if !node.style().position.is_out_of_flow() {
            return Some(active.clone());
        }

        // The active chain is a suffix of the native ancestors of this child. A containing
        // block can skip a native wrapper. Its own positioned ancestors can skip farther.
        for ancestor in
            std::iter::successors(node.positioning_parent(), |node| node.positioning_parent())
        {
            if let Some(clip) = std::iter::successors(Some(active), |clip| clip.outer.as_ref())
                .find(|clip| clip.mask.owner == ancestor.id())
            {
                return Some(clip.clone());
            }
        }
        None
    }

    pub(crate) fn contains(&self, pos: (f32, f32)) -> bool {
        std::iter::successors(Some(self), |clip| clip.outer.as_deref())
            .all(|clip| clip.mask.region.region.contains_point(pos.0, pos.1))
    }
}

/// An unchanged child clip reuses its existing node and mask for all descendants.
pub(crate) fn same_chain(
    current: &Option<Rc<PositioningClips>>,
    next: &Option<Rc<PositioningClips>>,
) -> bool {
    match (current, next) {
        (None, None) => true,
        (Some(current), Some(next)) => Rc::ptr_eq(current, next),
        _ => false,
    }
}
