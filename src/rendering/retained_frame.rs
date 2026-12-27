use std::rc::Rc;

use peniko::kurbo::{Affine, Rect};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{
    errors::{AppError, Result},
    rendering::backend::{
        Canvas, CanvasSurface, RetainedLayerDescriptor, RetainedNodeId, RetainedParent,
        RetainedScene,
    },
};

const ROOT_ID: RetainedNodeId = RetainedNodeId::new(u64::MAX, 0);
const OVERFLOW_OWNER: u64 = u64::MAX - 1;

#[derive(Clone)]
struct FrameScene {
    id: RetainedNodeId,
    canvas: Rc<Canvas>,
    transform: Affine,
    translation_damage: Option<Rect>,
}

#[derive(Clone)]
struct FrameLayer {
    id: RetainedNodeId,
    descriptor: Rc<RetainedLayerDescriptor>,
    revision: u64,
}

#[derive(Clone, Copy, PartialEq)]
struct SceneIdentity {
    canvas: usize,
    transform: Affine,
    translation_damage: Option<Rect>,
}

#[derive(Default)]
struct RetainedFrameStorage {
    scenes: Vec<FrameScene>,
    layers: Vec<FrameLayer>,
    ids: FxHashSet<RetainedNodeId>,
    non_root_parents: FxHashMap<RetainedNodeId, RetainedNodeId>,
    root_order: Vec<RetainedNodeId>,
    non_root_children: FxHashMap<RetainedNodeId, Vec<RetainedNodeId>>,
    invalidated: Vec<Rect>,
    known_scenes: FxHashMap<RetainedNodeId, SceneIdentity>,
    known_layers: FxHashMap<RetainedNodeId, u64>,
}

impl RetainedFrameStorage {
    fn clear_frame(&mut self) {
        self.scenes.clear();
        self.layers.clear();
        self.ids.clear();
        self.non_root_parents.clear();
        self.root_order.clear();
        self.non_root_children.clear();
        self.invalidated.clear();
    }
}

pub(crate) struct RetainedFrameDescription {
    surface: CanvasSurface,
    storage: RetainedFrameStorage,
}

/// Records the painter-ordered retained tree produced by one UI traversal.
///
/// Cached widget scenes become independent retained nodes. Drawing performed directly through
/// `RenderCtx::scene` is flushed into stable synthetic nodes at visual boundaries, preserving
/// painter order without rebuilding a flat root Canvas. Visual layers retain the hierarchy
/// needed to wrap cached descendants.
pub(crate) struct RetainedFrameRecorder {
    surface: CanvasSurface,
    storage: RetainedFrameStorage,
    parent_stack: Vec<RetainedNodeId>,
    direct_segment: u32,
    overflow_segment: u32,
    force_record_all: bool,
    foreground_starts: Vec<ForegroundStart>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ForegroundStart {
    parent: RetainedNodeId,
    offset: usize,
    depth: usize,
}

pub(crate) struct ForegroundFragment {
    parent: RetainedNodeId,
    nodes: Vec<RetainedNodeId>,
}

impl RetainedFrameRecorder {
    // Windows acceptance is test-only; only the macOS feature exposes a non-test harness.
    #[cfg(any(test, all(target_os = "macos", feature = "native-window-tests")))]
    pub(crate) fn new(size: (u32, u32), scale_factor: f32) -> Self {
        Self::with_storage(
            CanvasSurface::from_logical(size, scale_factor).unwrap(),
            RetainedFrameStorage::default(),
            true,
        )
    }

    fn with_storage(
        surface: CanvasSurface,
        storage: RetainedFrameStorage,
        force_record_all: bool,
    ) -> Self {
        debug_assert!(storage.scenes.is_empty());
        debug_assert!(storage.layers.is_empty());
        debug_assert!(storage.ids.is_empty());
        debug_assert!(storage.non_root_parents.is_empty());
        debug_assert!(storage.root_order.is_empty());
        debug_assert!(storage.non_root_children.is_empty());
        debug_assert!(storage.invalidated.is_empty());
        Self {
            surface,
            storage,
            parent_stack: Vec::new(),
            direct_segment: 0,
            overflow_segment: 0,
            force_record_all,
            foreground_starts: Vec::new(),
        }
    }

    pub(crate) fn append_cached(
        &mut self,
        target: &mut Canvas,
        id: RetainedNodeId,
        canvas: &Rc<Canvas>,
        transform: Affine,
    ) -> Result<()> {
        self.prepare_widget_node(target, id)?;
        self.record_scene(id, canvas, transform, None);
        Ok(())
    }

    pub(crate) fn append_cached_bounded(
        &mut self,
        target: &mut Canvas,
        id: RetainedNodeId,
        canvas: &Rc<Canvas>,
        transform: Affine,
        damage_bounds: Rect,
    ) -> Result<()> {
        self.prepare_widget_node(target, id)?;
        self.record_scene(id, canvas, transform, Some(damage_bounds));
        Ok(())
    }

    pub(crate) fn begin_overflow_layer(
        &mut self,
        target: &mut Canvas,
        revision: u64,
        descriptor: &RetainedLayerDescriptor,
    ) -> Result<RetainedNodeId> {
        self.flush_target(target)?;
        let parent = self.current_parent().node;
        let children = if parent == ROOT_ID {
            Some(&self.storage.root_order)
        } else {
            self.storage.non_root_children.get(&parent)
        };
        let previous = children
            .filter(|children| {
                self.foreground_starts
                    .last()
                    .is_none_or(|start| start.parent != parent || children.len() > start.offset)
            })
            .and_then(|children| children.last());
        if let Some(&id) = previous
            && id.owner == OVERFLOW_OWNER
            && self.storage.known_layers.get(&id) == Some(&revision)
        {
            // Compatible adjacent draws share one rounded mask. Reuse cannot cross an
            // intervening escaped draw, a different clip, or an explicit effect layer.
            self.parent_stack.push(id);
            return Ok(id);
        }

        let next = self.overflow_segment.checked_add(1).ok_or_else(|| {
            AppError::RetainedFrame("too many overflow clip scopes in one frame".into())
        })?;
        let id = RetainedNodeId::new(OVERFLOW_OWNER, next);
        self.overflow_segment = next;
        self.storage.ids.insert(id);
        self.record_layer(id, revision, descriptor.clone());
        Ok(id)
    }

    pub(crate) fn begin_layer(
        &mut self,
        direct: &mut Canvas,
        id: RetainedNodeId,
        revision: u64,
        descriptor: RetainedLayerDescriptor,
    ) -> Result<()> {
        self.prepare_widget_node(direct, id)?;
        self.record_layer(id, revision, descriptor);
        Ok(())
    }

    fn record_layer(
        &mut self,
        id: RetainedNodeId,
        revision: u64,
        descriptor: RetainedLayerDescriptor,
    ) {
        self.register(id);
        let changed =
            self.force_record_all || self.storage.known_layers.get(&id) != Some(&revision);
        self.storage.known_layers.insert(id, revision);
        if changed {
            self.storage.layers.push(FrameLayer {
                id,
                descriptor: Rc::new(descriptor),
                revision,
            });
        }
        self.parent_stack.push(id);
    }

    pub(crate) fn end_layer(&mut self, direct: &mut Canvas, id: RetainedNodeId) -> Result<()> {
        if self.parent_stack.last() != Some(&id) {
            return Err(AppError::RetainedFrame(format!(
                "retained layer {:?} was closed out of order",
                id
            )));
        }
        self.flush_target(direct)?;
        self.parent_stack.pop();
        Ok(())
    }

    pub(crate) fn invalidate_rect(&mut self, rect: Rect) {
        self.storage.invalidated.push(rect);
    }

    pub(crate) fn layer_id(&self) -> RetainedNodeId {
        self.current_parent().node
    }

    pub(crate) fn begin_foreground_fragment(
        &mut self,
        target: &mut Canvas,
    ) -> Result<ForegroundStart> {
        self.flush_target(target)?;
        let parent = self.layer_id();
        let start = ForegroundStart {
            parent,
            offset: self.child_order(parent).len(),
            depth: self.foreground_starts.len(),
        };
        self.foreground_starts.push(start);
        Ok(start)
    }

    pub(crate) fn finish_foreground_fragment(
        &mut self,
        target: &mut Canvas,
        start: ForegroundStart,
    ) -> Result<ForegroundFragment> {
        self.validate_foreground_parent(start.parent)?;
        if self.foreground_starts.last() != Some(&start) {
            return Err(AppError::RetainedFrame(
                "foreground fragments must close in recording order".into(),
            ));
        }
        self.flush_target(target)?;
        self.foreground_starts.pop();
        Ok(ForegroundFragment {
            parent: start.parent,
            nodes: self.child_order(start.parent).split_off(start.offset),
        })
    }

    pub(crate) fn append_foreground(
        &mut self,
        target: &mut Canvas,
        fragment: ForegroundFragment,
    ) -> Result<()> {
        self.validate_foreground_parent(fragment.parent)?;
        self.flush_target(target)?;
        self.child_order(fragment.parent).extend(fragment.nodes);
        Ok(())
    }

    fn validate_foreground_parent(&self, parent: RetainedNodeId) -> Result<()> {
        if self.layer_id() != parent {
            return Err(AppError::RetainedFrame(
                "a foreground fragment must stay inside its recording layer".into(),
            ));
        }
        Ok(())
    }

    fn child_order(&mut self, parent: RetainedNodeId) -> &mut Vec<RetainedNodeId> {
        if parent == ROOT_ID {
            &mut self.storage.root_order
        } else {
            self.storage.non_root_children.entry(parent).or_default()
        }
    }

    pub(crate) fn finish(mut self, mut direct: Canvas) -> Result<RetainedFrameDescription> {
        self.flush_target(&mut direct)?;
        if !self.parent_stack.is_empty() || !self.foreground_starts.is_empty() {
            return Err(AppError::RetainedFrame(
                "retained frame ended with unclosed visual layers".into(),
            ));
        }
        Ok(RetainedFrameDescription {
            surface: self.surface,
            storage: self.storage,
        })
    }

    fn flush_target(&mut self, target: &mut Canvas) -> Result<()> {
        if target.draw_count() == 0 {
            return Ok(());
        }
        if !target.is_closed_for_append() {
            return Err(AppError::RetainedFrame(
                "a direct Canvas layer cannot span a cached widget scene; record the visual boundary as a retained layer"
                    .into(),
            ));
        }
        let next_segment = self.direct_segment.checked_add(1).ok_or_else(|| {
            AppError::RetainedFrame("too many direct drawing segments in one frame".into())
        })?;
        let id = RetainedNodeId::new(u64::MAX, next_segment);
        let direct = std::mem::replace(target, Canvas::with_surface(self.surface));
        self.direct_segment = next_segment;
        // Direct IDs are fresh by the checked segment counter and the reserved owner namespace.
        self.storage.ids.insert(id);
        self.record_scene(id, &Rc::new(direct), Affine::IDENTITY, None);
        Ok(())
    }

    fn current_parent(&self) -> RetainedParent {
        // An empty stack denotes the implicit root, which callers cannot open or close.
        RetainedParent::content(match self.parent_stack.last() {
            Some(&parent) => parent,
            None => ROOT_ID,
        })
    }

    fn prepare_widget_node(&mut self, target: &mut Canvas, id: RetainedNodeId) -> Result<()> {
        if id.owner >= OVERFLOW_OWNER {
            return Err(AppError::RetainedFrame(
                "the root, overflow and direct-drawing owners are reserved".into(),
            ));
        }
        // Claim once, before flushing. A direct segment uses another namespace; flushing cannot
        // collide with this claim. On failure no tree metadata or Canvas content is published.
        if !self.storage.ids.insert(id) {
            return Err(AppError::RetainedFrame(format!(
                "retained node {:?} was rendered more than once",
                id
            )));
        }
        if let Err(error) = self.flush_target(target) {
            self.storage.ids.remove(&id);
            return Err(error);
        }
        Ok(())
    }

    fn register(&mut self, id: RetainedNodeId) {
        let parent = self.current_parent();
        if parent.node != ROOT_ID {
            self.storage.non_root_parents.insert(id, parent.node);
        }
        self.child_order(parent.node).push(id);
    }

    fn record_scene(
        &mut self,
        id: RetainedNodeId,
        canvas: &Rc<Canvas>,
        transform: Affine,
        translation_damage: Option<Rect>,
    ) {
        self.register(id);
        let identity = SceneIdentity {
            canvas: Rc::as_ptr(canvas) as usize,
            transform,
            translation_damage,
        };
        let changed =
            self.force_record_all || self.storage.known_scenes.get(&id) != Some(&identity);
        self.storage.known_scenes.insert(id, identity);
        if changed {
            // This is a one-frame transaction payload, not a retained cache. `apply` drains it
            // after a successful commit; only `RetainedUiScene::scenes` owns live node state.
            self.storage.scenes.push(FrameScene {
                id,
                canvas: canvas.clone(),
                transform,
                translation_damage,
            });
        }
    }
}

/// Persistent per-window UI scene. Only node and hierarchy differences collected by a frame
/// recorder are committed to Tileink, so an unchanged UI traversal advances neither scene version
/// nor GPU data.
pub(crate) struct RetainedUiScene {
    scene: RetainedScene,
    scratch: RetainedFrameStorage,
    scenes: FxHashMap<RetainedNodeId, FrameScene>,
    layers: FxHashMap<RetainedNodeId, FrameLayer>,
    non_root_parents: FxHashMap<RetainedNodeId, RetainedNodeId>,
    root_order: Vec<RetainedNodeId>,
    non_root_children: FxHashMap<RetainedNodeId, Vec<RetainedNodeId>>,
    surface: CanvasSurface,
}

impl RetainedUiScene {
    pub(crate) fn new(surface: CanvasSurface) -> Result<Self> {
        Ok(Self {
            scene: RetainedScene::with_surface(surface, ROOT_ID)?,
            scratch: RetainedFrameStorage::default(),
            scenes: FxHashMap::default(),
            layers: FxHashMap::default(),
            non_root_parents: FxHashMap::default(),
            root_order: Vec::new(),
            non_root_children: FxHashMap::default(),
            surface,
        })
    }

    pub(crate) fn scene(&self) -> &RetainedScene {
        &self.scene
    }

    pub(crate) fn begin_frame(&mut self, surface: CanvasSurface) -> RetainedFrameRecorder {
        RetainedFrameRecorder::with_storage(
            surface,
            std::mem::take(&mut self.scratch),
            self.surface.scale_factor() != surface.scale_factor(),
        )
    }

    pub(crate) fn apply(&mut self, frame: RetainedFrameDescription) -> Result<()> {
        let RetainedFrameDescription {
            surface,
            mut storage,
        } = frame;
        let scale_changed = self.surface.scale_factor() != surface.scale_factor();
        let desired_ids = &storage.ids;
        let desired_parents = &storage.non_root_parents;
        let hierarchy_changed = self.root_order != storage.root_order
            || self.non_root_children != storage.non_root_children;
        let mut working_root = if scale_changed || hierarchy_changed {
            self.root_order.clone()
        } else {
            Vec::new()
        };
        let mut working_children = if scale_changed || hierarchy_changed {
            self.non_root_children.clone()
        } else {
            FxHashMap::default()
        };
        let mut removed_roots = Vec::new();
        let mut transaction = self.scene.transaction();

        if scale_changed {
            // Tileink validates every live child against the new scale. Removing old-scale leaves
            // before resize makes the scale transition atomic instead of requiring a full scene
            // object replacement and renderer cursor reset.
            for &id in &self.root_order {
                transaction.remove_subtree(id);
            }
            working_root.clear();
            working_children.clear();
            transaction.set_surface(surface);
        } else {
            if self.surface != surface {
                transaction.set_surface(surface);
            }
            if hierarchy_changed {
                for &id in self.scenes.keys().chain(self.layers.keys()) {
                    let parent = retained_parent(&self.non_root_parents, id);
                    if !desired_ids.contains(&id)
                        && (parent.node == ROOT_ID || desired_ids.contains(&parent.node))
                    {
                        removed_roots.push(id);
                    }
                }
                for children in working_children.values_mut() {
                    children.retain(|id| desired_ids.contains(id));
                }
                working_root.retain(|id| desired_ids.contains(id));
            }
        }

        if !scale_changed {
            for scene in &storage.scenes {
                if let Some(current) = self.scenes.get(&scene.id) {
                    if !Rc::ptr_eq(&current.canvas, &scene.canvas) {
                        transaction.replace_scene(scene.id, scene.canvas.clone());
                    }
                    if current.transform != scene.transform {
                        if let Some(bounds) = scene.translation_damage
                            && affine_linear_part_eq(current.transform, scene.transform)
                        {
                            transaction.set_bounded_translation(scene.id, scene.transform, bounds);
                        } else {
                            transaction.set_transform(scene.id, scene.transform);
                        }
                    } else if current.translation_damage != scene.translation_damage {
                        if let Some(bounds) = scene.translation_damage {
                            transaction.set_bounded_translation(scene.id, scene.transform, bounds);
                        } else {
                            transaction.set_transform(scene.id, scene.transform);
                        }
                    }
                } else if self.layers.contains_key(&scene.id) {
                    return Err(AppError::RetainedFrame(format!(
                        "retained node {:?} changed kind",
                        scene.id
                    )));
                }
            }
            for layer in &storage.layers {
                if let Some(current) = self.layers.get(&layer.id) {
                    if current.revision != layer.revision {
                        transaction.update_layer(layer.id, (*layer.descriptor).clone());
                    }
                } else if self.scenes.contains_key(&layer.id) {
                    return Err(AppError::RetainedFrame(format!(
                        "retained node {:?} changed kind",
                        layer.id
                    )));
                }
            }
            if hierarchy_changed {
                // A drag preview can move a cached child out of a clip layer while removing that
                // layer in the same frame. Install its new parent first, then reparent the child;
                // removing the old subtree any earlier would delete the child before Tileink sees
                // its transform/reparent operations. This fixes the transaction ordering at the
                // root cause rather than suppressing the resulting MissingNode error.
                for layer in &storage.layers {
                    if self.layers.contains_key(&layer.id) {
                        continue;
                    }
                    let parent = retained_parent(desired_parents, layer.id);
                    transaction.insert_layer(parent, None, layer.id, (*layer.descriptor).clone());
                    push_working_child(&mut working_root, &mut working_children, parent, layer.id);
                }
                for &id in desired_ids {
                    if !self.scenes.contains_key(&id) && !self.layers.contains_key(&id) {
                        continue;
                    }
                    let current_parent = retained_parent(&self.non_root_parents, id);
                    let desired_parent = retained_parent(desired_parents, id);
                    if current_parent != desired_parent {
                        transaction.reparent(id, desired_parent, None);
                        remove_working_child(
                            &mut working_root,
                            &mut working_children,
                            current_parent,
                            id,
                        );
                        push_working_child(
                            &mut working_root,
                            &mut working_children,
                            desired_parent,
                            id,
                        );
                    }
                }
                for id in removed_roots {
                    transaction.remove_subtree(id);
                }
            }
        }

        if scale_changed || hierarchy_changed {
            // Layers are recorded before their descendants, so inserting all new layers first
            // makes every parent available before scene leaves are installed.
            if scale_changed {
                for layer in &storage.layers {
                    let parent = retained_parent(desired_parents, layer.id);
                    transaction.insert_layer(parent, None, layer.id, (*layer.descriptor).clone());
                    push_working_child(&mut working_root, &mut working_children, parent, layer.id);
                }
            }
            for scene in &storage.scenes {
                if !scale_changed && self.scenes.contains_key(&scene.id) {
                    continue;
                }
                let parent = retained_parent(desired_parents, scene.id);
                if let Some(bounds) = scene.translation_damage {
                    transaction.insert_bounded_scene(
                        parent,
                        None,
                        scene.id,
                        scene.canvas.clone(),
                        scene.transform,
                        bounds,
                    );
                } else {
                    transaction.insert_scene(
                        parent,
                        None,
                        scene.id,
                        scene.canvas.clone(),
                        scene.transform,
                    );
                }
                push_working_child(&mut working_root, &mut working_children, parent, scene.id);
            }
        }

        if scale_changed || hierarchy_changed {
            if working_root != storage.root_order {
                for (id, before) in reorder_moves(&working_root, &storage.root_order) {
                    transaction.move_before(id, before);
                }
            }
            for (&parent, desired) in &storage.non_root_children {
                let current = working_children.get(&parent).map_or(&[][..], Vec::as_slice);
                if current != desired {
                    for (id, before) in reorder_moves(current, desired) {
                        transaction.move_before(id, before);
                    }
                }
            }
        }
        for rect in storage.invalidated.drain(..) {
            transaction.invalidate_rect(rect);
        }
        transaction.commit()?;

        if scale_changed || hierarchy_changed {
            self.scenes.retain(|id, _| desired_ids.contains(id));
            self.layers.retain(|id, _| desired_ids.contains(id));
            std::mem::swap(&mut self.non_root_parents, &mut storage.non_root_parents);
        }
        // Consume this frame's committed payload while preserving the Vec allocation in `scratch`
        // for the next frame. Replaced canvases lose their old persistent reference here.
        for scene in storage.scenes.drain(..) {
            let replace = self.scenes.get(&scene.id).is_none_or(|current| {
                !Rc::ptr_eq(&current.canvas, &scene.canvas)
                    || current.transform != scene.transform
                    || current.translation_damage != scene.translation_damage
            });
            if replace {
                self.scenes.insert(scene.id, scene);
            }
        }
        for layer in storage.layers.drain(..) {
            let replace = self
                .layers
                .get(&layer.id)
                .is_none_or(|current| current.revision != layer.revision);
            if replace {
                self.layers.insert(layer.id, layer);
            }
        }
        if scale_changed || hierarchy_changed {
            std::mem::swap(&mut self.root_order, &mut storage.root_order);
            std::mem::swap(&mut self.non_root_children, &mut storage.non_root_children);
        }
        self.surface = surface;
        storage
            .known_scenes
            .retain(|id, _| desired_ids.contains(id));
        storage
            .known_layers
            .retain(|id, _| desired_ids.contains(id));
        storage.clear_frame();
        self.scratch = storage;
        Ok(())
    }
}

fn affine_linear_part_eq(left: Affine, right: Affine) -> bool {
    left.as_coeffs()[..4] == right.as_coeffs()[..4]
}

fn retained_parent(
    non_root_parents: &FxHashMap<RetainedNodeId, RetainedNodeId>,
    id: RetainedNodeId,
) -> RetainedParent {
    RetainedParent::content(non_root_parents.get(&id).copied().unwrap_or(ROOT_ID))
}

fn remove_working_child(
    root: &mut Vec<RetainedNodeId>,
    children: &mut FxHashMap<RetainedNodeId, Vec<RetainedNodeId>>,
    parent: RetainedParent,
    id: RetainedNodeId,
) {
    if parent.node == ROOT_ID {
        root.retain(|current| *current != id);
    } else if let Some(children) = children.get_mut(&parent.node) {
        children.retain(|current| *current != id);
    }
}

fn push_working_child(
    root: &mut Vec<RetainedNodeId>,
    children: &mut FxHashMap<RetainedNodeId, Vec<RetainedNodeId>>,
    parent: RetainedParent,
    id: RetainedNodeId,
) {
    if parent.node == ROOT_ID {
        root.push(id);
    } else {
        children.entry(parent.node).or_default().push(id);
    }
}

fn reorder_moves(
    current: &[RetainedNodeId],
    desired: &[RetainedNodeId],
) -> Vec<(RetainedNodeId, RetainedNodeId)> {
    let first_mismatch = current
        .iter()
        .zip(desired)
        .position(|(current, desired)| current != desired);
    let Some(first_mismatch) = first_mismatch else {
        return Vec::new();
    };
    let matching_suffix = current[first_mismatch..]
        .iter()
        .rev()
        .zip(desired[first_mismatch..].iter().rev())
        .take_while(|(current, desired)| current == desired)
        .count();
    let mismatch_end = current.len() - matching_suffix;
    let map_start = first_mismatch.saturating_sub(1);
    let map_end = (mismatch_end + 1).min(current.len());
    let mut previous = FxHashMap::default();
    let mut next = FxHashMap::default();
    for index in map_start..map_end {
        let id = current[index];
        previous.insert(
            id,
            (index > map_start).then(|| current[index.saturating_sub(1)]),
        );
        next.insert(id, (index + 1 < map_end).then(|| current[index + 1]));
    }
    let mut moves = Vec::new();
    for pair in desired[first_mismatch..map_end].windows(2).rev() {
        let (id, before) = (pair[0], pair[1]);
        if next.get(&id).copied().flatten() == Some(before) {
            continue;
        }
        let old_previous = previous[&id];
        let old_next = next[&id];
        if let Some(old_previous) = old_previous {
            next.insert(old_previous, old_next);
        }
        if let Some(old_next) = old_next {
            previous.insert(old_next, old_previous);
        }
        let insert_previous = previous[&before];
        previous.insert(id, insert_previous);
        next.insert(id, Some(before));
        previous.insert(before, Some(id));
        if let Some(insert_previous) = insert_previous {
            next.insert(insert_previous, Some(id));
        }
        moves.push((id, before));
    }
    moves
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod recorder_tests;
