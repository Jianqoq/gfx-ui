//! Typed drag-and-drop transactions built on the normal pointer dispatch path.
//!
//! [`DragDropContext`] is intentionally independent of any particular list or visual. Sources
//! provide typed payloads, targets decide whether to accept them, and both observe one explicit
//! lifecycle. Target resolution reuses Scene's current hit path instead of approximating it from
//! rectangles, preserving portal, clipping, modal-scope, and z-order semantics.

mod motion;
mod reorder;
mod types;

use std::{cell::RefCell, rc::Rc};

use anyhow::Result;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    input::CursorIcon,
    interaction::{
        component_event::{DragEnded, DragStarted},
        edge_auto_scroll::EdgeAutoScroll,
    },
    scene::event_ctx::EventCtx,
    var::StateCell,
};

pub use motion::{DragMotion, DragPreview, DragPreviewController, ReorderMotion};
pub use reorder::{
    ReorderAxis, ReorderController, ReorderId, ReorderInteraction, ReorderOperation,
    ReorderPlacement,
};
pub use types::{DragAutoScroll, DragAxis, DragDropEvent, DragDropPhase, DragSource, DropTarget};

type DragCallback<T> = Rc<dyn Fn(&DragDropEvent<T>) -> Result<()>>;
type AcceptCallback<T> = Rc<dyn Fn(&T, ElementId) -> bool>;

struct RegisteredTarget<T> {
    accepts: AcceptCallback<T>,
    callback: Option<DragCallback<T>>,
    active: Option<StateCell<bool>>,
    priority: i32,
    allow_self: bool,
    auto_scroll: Option<EdgeAutoScroll>,
}

impl<T> Clone for RegisteredTarget<T> {
    fn clone(&self) -> Self {
        Self {
            accepts: self.accepts.clone(),
            callback: self.callback.clone(),
            active: self.active.clone(),
            priority: self.priority,
            allow_self: self.allow_self,
            auto_scroll: self.auto_scroll.clone(),
        }
    }
}

struct DragSession<T> {
    payload: Rc<T>,
    source: ElementId,
    source_callback: Option<DragCallback<T>>,
    active_target: Option<ElementId>,
    preview: DragPreview,
    position: (f32, f32),
    grab_offset: Option<(f32, f32)>,
}

#[derive(Clone)]
struct DragEventSource<T> {
    payload: Rc<T>,
    source: ElementId,
    grab_offset: Option<(f32, f32)>,
}

impl<T> DragSession<T> {
    fn event_source(&self) -> DragEventSource<T> {
        DragEventSource {
            payload: self.payload.clone(),
            source: self.source,
            grab_offset: self.grab_offset,
        }
    }
}

struct DragStartConfig<T> {
    callback: Option<DragCallback<T>>,
    cursor: CursorIcon,
    preview: DragPreview,
}

struct DragDropInner<T> {
    targets: FxHashMap<ElementId, RegisteredTarget<T>>,
    target_unmounts: FxHashSet<ElementId>,
    session: Option<DragSession<T>>,
}

impl<T> Default for DragDropInner<T> {
    fn default() -> Self {
        Self {
            targets: FxHashMap::default(),
            target_unmounts: FxHashSet::default(),
            session: None,
        }
    }
}

/// Shared typed drag/drop route for a window or component subtree.
pub struct DragDropContext<T> {
    inner: Rc<RefCell<DragDropInner<T>>>,
}

impl<T> Clone for DragDropContext<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: 'static> Default for DragDropContext<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> DragDropContext<T> {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(DragDropInner::default())),
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.inner.borrow().session.is_some()
    }

    pub fn active_target(&self) -> Option<ElementId> {
        self.inner
            .borrow()
            .session
            .as_ref()
            .and_then(|session| session.active_target)
    }

    /// Attach a typed drag source to an existing widget.
    pub fn attach_source<W: Widget>(
        &self,
        ctx: &mut BuildContext<'_>,
        widget: &mut W,
        source: DragSource<T>,
    ) -> Result<()> {
        let id = widget.id();
        let preview = source.preview.clone();
        let start_context = self.clone();
        let payload = source.payload.clone();
        let config = DragStartConfig {
            callback: source.callback.clone(),
            cursor: source.cursor,
            preview,
        };
        widget.on_drag_started(ctx, move |ctx| {
            start_context.start(ctx, id, (ctx.event.x, ctx.event.y), &payload, &config)
        });

        let drag_context = self.clone();
        widget.on_drag(ctx, move |ctx| {
            if ctx.event.id == id {
                drag_context.move_pointer(ctx, (ctx.event.x, ctx.event.y))?;
            }
            Ok(())
        });

        let end_context = self.clone();
        widget.on_drag_ended(ctx, move |ctx| {
            if ctx.event.id == id {
                end_context.finish(ctx, (ctx.event.x, ctx.event.y))?;
            }
            Ok(())
        });
        let unmount_context = self.clone();
        ctx.event_hooks.on_unmount(
            id,
            Box::new(move |ctx| unmount_context.unregister_source(ctx, id)),
        );
        Ok(())
    }

    /// Register a widget as a target. Registering the same widget again replaces its descriptor.
    pub fn attach_target<W: Widget>(
        &self,
        ctx: &mut BuildContext<'_>,
        widget: &W,
        target: DropTarget<T>,
    ) {
        let auto_scroll = target.auto_scroll.map(|config| {
            let scroll_by = config.scroll_by;
            EdgeAutoScroll::build(ctx, widget, config.options, move |x, y| scroll_by(x, y))
        });
        let id = widget.id();
        let registration = RegisteredTarget {
            accepts: target.accepts,
            callback: target.callback,
            active: target.active,
            priority: target.priority,
            allow_self: target.allow_self,
            auto_scroll,
        };
        let (previous, install_unmount) = {
            let mut inner = self.inner.borrow_mut();
            let previous = replace_registered_target(&mut inner, id, registration);
            let install_unmount = inner.target_unmounts.insert(id);
            (previous, install_unmount)
        };
        if let Some(runtime) = previous.and_then(|target| target.auto_scroll) {
            runtime.retire(ctx);
        }
        if install_unmount {
            let unmount_context = self.clone();
            ctx.event_hooks.on_unmount(
                id,
                Box::new(move |ctx| {
                    unmount_context
                        .inner
                        .borrow_mut()
                        .target_unmounts
                        .remove(&id);
                    unmount_context.unregister_target(ctx, id)
                }),
            );
        }
    }

    /// Remove a dynamically owned target before its widget is recycled or removed.
    pub fn unregister_target(&self, ctx: &mut BuildContext<'_>, id: ElementId) -> Result<()> {
        let Some(target) = self.inner.borrow_mut().targets.remove(&id) else {
            return Ok(());
        };
        set_active(&target, false);
        if let Some(runtime) = &target.auto_scroll {
            runtime.retire(ctx);
        }

        let left = {
            let mut inner = self.inner.borrow_mut();
            let Some(session) = inner.session.as_mut() else {
                return Ok(());
            };
            if session.active_target != Some(id) {
                return Ok(());
            }
            session.active_target = None;
            drag_event(
                DragDropPhase::Left,
                session.event_source(),
                Some(id),
                session.position,
                None,
                None,
            )
        };
        if let Some(callback) = target.callback {
            callback(&left)?;
        }
        Ok(())
    }

    fn unregister_source(&self, ctx: &mut BuildContext<'_>, id: ElementId) -> Result<()> {
        let session = {
            let mut inner = self.inner.borrow_mut();
            if inner
                .session
                .as_ref()
                .is_some_and(|session| session.source == id)
            {
                inner.session.take()
            } else {
                None
            }
        };
        let Some(session) = session else {
            return Ok(());
        };

        let mut left_event = None;
        let mut target_callback = None;
        if let Some(target) = session.active_target
            && let Some(descriptor) = self.inner.borrow().targets.get(&target).cloned()
        {
            set_active(&descriptor, false);
            stop_auto_scroll_from_build(ctx, &descriptor);
            left_event = Some(drag_event(
                DragDropPhase::Left,
                session.event_source(),
                Some(target),
                session.position,
                None,
                None,
            ));
            target_callback = descriptor.callback;
        }
        let source_event = drag_event(
            DragDropPhase::Cancelled,
            session.event_source(),
            None,
            session.position,
            None,
            None,
        );
        session.preview.abort(ctx);
        notify_cancellation_callbacks(
            target_callback.as_ref(),
            left_event.as_ref(),
            session.source_callback.as_ref(),
            &source_event,
        )
    }

    /// Cancel the active transaction and deliver source/target cleanup before returning.
    pub fn cancel<E>(&self, ctx: &mut EventCtx<'_, E>) -> Result<()> {
        self.complete_without_drop(ctx, DragDropPhase::Cancelled)
    }

    fn start(
        &self,
        ctx: &mut EventCtx<'_, DragStarted>,
        source: ElementId,
        position: (f32, f32),
        payload: &Rc<dyn Fn() -> Result<Option<T>>>,
        config: &DragStartConfig<T>,
    ) -> Result<()> {
        if self.is_dragging() {
            self.complete_without_drop(ctx, DragDropPhase::Cancelled)?;
        }
        let Some(payload) = payload()? else {
            return Ok(());
        };
        let payload = Rc::new(payload);
        let grab_offset = ctx
            .global_pos
            .get(&source)
            .map(|origin| (position.0 - origin.0, position.1 - origin.1));
        self.inner.borrow_mut().session = Some(DragSession {
            payload: payload.clone(),
            source,
            source_callback: config.callback.clone(),
            active_target: None,
            preview: config.preview.clone(),
            position,
            grab_offset,
        });
        if let Err(error) = config.preview.begin(ctx, position) {
            return Err(crate::errors::TeardownErrors::with_cleanup(
                error,
                self.fail(ctx, position),
            ));
        }
        ctx.set_cursor_icon(config.cursor);
        if let Some(callback) = &config.callback {
            let event = drag_event(
                DragDropPhase::Started,
                DragEventSource {
                    payload,
                    source,
                    grab_offset,
                },
                None,
                position,
                None,
                None,
            );
            if let Err(error) = callback(&event) {
                return Err(crate::errors::TeardownErrors::with_cleanup(
                    error,
                    self.fail(ctx, position),
                ));
            }
        }
        self.update(ctx, position)
    }

    fn move_pointer(
        &self,
        ctx: &mut EventCtx<'_, crate::interaction::component_event::Dragging>,
        position: (f32, f32),
    ) -> Result<()> {
        self.update(ctx, position)?;
        if let Some(preview) = self
            .inner
            .borrow()
            .session
            .as_ref()
            .map(|session| session.preview.clone())
        {
            preview.move_to(ctx, position);
        }
        let source_event = self.inner.borrow().session.as_ref().and_then(|session| {
            session.source_callback.as_ref().map(|callback| {
                (
                    callback.clone(),
                    self.event_for(
                        ctx,
                        session,
                        session.active_target,
                        DragDropPhase::Moved,
                        position,
                    ),
                )
            })
        });
        if let Some((callback, event)) = source_event
            && let Err(error) = event.and_then(|event| callback(&event))
        {
            return Err(crate::errors::TeardownErrors::with_cleanup(
                error,
                self.fail(ctx, position),
            ));
        }
        Ok(())
    }

    fn update<E>(&self, ctx: &mut EventCtx<'_, E>, position: (f32, f32)) -> Result<()> {
        if let Some(session) = self.inner.borrow_mut().session.as_mut() {
            session.position = position;
        }
        let Some((event_source, old_target)) = self.session_snapshot() else {
            return Ok(());
        };
        let new_target =
            self.resolve_target(ctx, event_source.payload.as_ref(), event_source.source);
        if old_target != new_target {
            // Retire ownership before user code runs. If `Left` fails, failure cleanup must not
            // deliver a duplicate `Left` to the same target.
            self.replace_session_target(None);
            if let Some(old) = old_target
                && let Err(error) = self.notify_target(ctx, old, DragDropPhase::Left, position)
            {
                return Err(crate::errors::TeardownErrors::with_cleanup(
                    error,
                    self.fail(ctx, position),
                ));
            }
            self.replace_session_target(new_target);
            if let Some(new) = new_target
                && let Err(error) = self.notify_target(ctx, new, DragDropPhase::Entered, position)
            {
                return Err(crate::errors::TeardownErrors::with_cleanup(
                    error,
                    self.fail(ctx, position),
                ));
            }
        }
        if let Some(target) = new_target {
            if let Err(error) = self.notify_target(ctx, target, DragDropPhase::Over, position) {
                return Err(crate::errors::TeardownErrors::with_cleanup(
                    error,
                    self.fail(ctx, position),
                ));
            }
            if let Err(error) = self.update_auto_scroll(ctx, target, position) {
                return Err(crate::errors::TeardownErrors::with_cleanup(
                    error,
                    self.fail(ctx, position),
                ));
            }
        }
        Ok(())
    }

    fn finish(&self, ctx: &mut EventCtx<'_, DragEnded>, position: (f32, f32)) -> Result<()> {
        if ctx.event.cancelled {
            return self.complete_without_drop(ctx, DragDropPhase::Cancelled);
        }
        self.update(ctx, position)?;
        let Some(session) = self.inner.borrow_mut().session.take() else {
            return Ok(());
        };
        let target = session.active_target;
        let descriptor = target.and_then(|id| self.inner.borrow().targets.get(&id).cloned());
        if let Some(descriptor) = descriptor.as_ref() {
            set_active(descriptor, false);
            stop_auto_scroll(ctx, descriptor);
        }

        let phase = if target.is_some() {
            DragDropPhase::Dropped
        } else {
            DragDropPhase::Cancelled
        };
        let delivered = (|| -> Result<_> {
            let event = self.event_for(ctx, &session, target, phase, position)?;
            if let Some(descriptor) = descriptor
                && let Some(callback) = descriptor.callback
            {
                callback(&event)?;
            }
            Ok(event)
        })();
        session.preview.finish(ctx);
        let event = delivered.map_err(|error| {
            crate::errors::TeardownErrors::with_cleanup(
                error,
                notify_source_failed(&session, position),
            )
        })?;
        if let Some(callback) = session.source_callback
            && let Err(error) = callback(&event)
        {
            return Err(error);
        }
        Ok(())
    }

    fn complete_without_drop<E>(
        &self,
        ctx: &mut EventCtx<'_, E>,
        phase: DragDropPhase,
    ) -> Result<()> {
        let Some(session) = self.inner.borrow_mut().session.take() else {
            return Ok(());
        };
        let position = session.position;
        let mut left_event = None;
        let mut target_callback = None;
        let mut errors = crate::errors::TeardownErrors::default();
        if let Some(target) = session.active_target
            && let Some(descriptor) = self.inner.borrow().targets.get(&target).cloned()
        {
            set_active(&descriptor, false);
            stop_auto_scroll(ctx, &descriptor);
            match self.event_for(ctx, &session, Some(target), DragDropPhase::Left, position) {
                Ok(event) => left_event = Some(event),
                Err(error) => errors.record_error(error.into()),
            }
            target_callback = descriptor.callback;
        }
        let source_event = drag_event(phase, session.event_source(), None, position, None, None);
        session.preview.finish(ctx);
        errors.record(notify_cancellation_callbacks(
            target_callback.as_ref(),
            left_event.as_ref(),
            session.source_callback.as_ref(),
            &source_event,
        ));
        errors.finish_anyhow()
    }

    fn fail<E>(&self, ctx: &mut EventCtx<'_, E>, position: (f32, f32)) -> Result<()> {
        let Some(session) = self.inner.borrow_mut().session.take() else {
            return Ok(());
        };
        // Release the controller borrow and retire presentation before invoking either user
        // callback. Reentrant target removal must not conflict with a borrowed registration.
        let descriptor = session
            .active_target
            .and_then(|target| self.inner.borrow().targets.get(&target).cloned());
        let mut errors = crate::errors::TeardownErrors::default();
        let mut left_event = None;
        if let Some(descriptor) = descriptor.as_ref() {
            set_active(descriptor, false);
            stop_auto_scroll(ctx, descriptor);
            match self.event_for(
                ctx,
                &session,
                session.active_target,
                DragDropPhase::Left,
                position,
            ) {
                Ok(event) => left_event = Some(event),
                Err(error) => errors.record_error(error.into()),
            }
        }
        session.preview.finish(ctx);
        let failed_event = drag_event(
            DragDropPhase::Failed,
            session.event_source(),
            None,
            position,
            None,
            None,
        );
        errors.record(notify_cancellation_callbacks(
            descriptor
                .as_ref()
                .and_then(|descriptor| descriptor.callback.as_ref()),
            left_event.as_ref(),
            session.source_callback.as_ref(),
            &failed_event,
        ));
        errors.finish_anyhow()
    }

    fn session_snapshot(&self) -> Option<(DragEventSource<T>, Option<ElementId>)> {
        self.inner
            .borrow()
            .session
            .as_ref()
            .map(|session| (session.event_source(), session.active_target))
    }

    fn replace_session_target(&self, target: Option<ElementId>) -> Option<ElementId> {
        self.inner
            .borrow_mut()
            .session
            .as_mut()
            .and_then(|session| std::mem::replace(&mut session.active_target, target))
    }

    fn resolve_target<E>(
        &self,
        ctx: &EventCtx<'_, E>,
        payload: &T,
        source: ElementId,
    ) -> Option<ElementId> {
        let inner = self.inner.borrow();
        resolve_target_from_path(
            ctx.scene.pointer_hit_path(),
            &inner.targets,
            payload,
            source,
            |id| ctx.scene.interaction_enabled(id),
        )
    }

    fn notify_target<E>(
        &self,
        ctx: &mut EventCtx<'_, E>,
        target: ElementId,
        phase: DragDropPhase,
        position: (f32, f32),
    ) -> Result<()> {
        let Some((event_source, _)) = self.session_snapshot() else {
            return Ok(());
        };
        let Some(descriptor) = self.inner.borrow().targets.get(&target).cloned() else {
            return Ok(());
        };
        set_active(
            &descriptor,
            matches!(phase, DragDropPhase::Entered | DragDropPhase::Over),
        );
        if phase == DragDropPhase::Left {
            stop_auto_scroll(ctx, &descriptor);
        }
        if let Some(callback) = descriptor.callback {
            callback(&drag_event_from_layout(
                ctx.tree,
                ctx.global_pos,
                event_source,
                Some(target),
                phase,
                position,
            )?)?;
        }
        Ok(())
    }

    fn event_for<E>(
        &self,
        ctx: &EventCtx<'_, E>,
        session: &DragSession<T>,
        target: Option<ElementId>,
        phase: DragDropPhase,
        position: (f32, f32),
    ) -> Result<DragDropEvent<T>> {
        drag_event_from_layout(
            ctx.tree,
            ctx.global_pos,
            session.event_source(),
            target,
            phase,
            position,
        )
    }

    fn update_auto_scroll<E>(
        &self,
        ctx: &mut EventCtx<'_, E>,
        target: ElementId,
        position: (f32, f32),
    ) -> Result<()> {
        let Some(descriptor) = self.inner.borrow().targets.get(&target).cloned() else {
            return Ok(());
        };
        let Some(runtime) = descriptor.auto_scroll.as_ref() else {
            return Ok(());
        };
        runtime.update(ctx, position)
    }
}

fn stop_auto_scroll<E, T>(ctx: &mut EventCtx<'_, E>, target: &RegisteredTarget<T>) {
    if let Some(runtime) = &target.auto_scroll {
        runtime.stop(ctx);
    }
}

fn stop_auto_scroll_from_build<T>(ctx: &mut BuildContext<'_>, target: &RegisteredTarget<T>) {
    if let Some(runtime) = &target.auto_scroll {
        runtime.stop_from_build(ctx);
    }
}

fn set_active<T>(target: &RegisteredTarget<T>, active: bool) {
    if let Some(state) = &target.active {
        state.set_if_changed(active);
    }
}

fn replace_registered_target<T>(
    inner: &mut DragDropInner<T>,
    id: ElementId,
    target: RegisteredTarget<T>,
) -> Option<RegisteredTarget<T>> {
    let remains_active = inner
        .session
        .as_ref()
        .is_some_and(|session| session.active_target == Some(id));
    let previous = inner.targets.insert(id, target);
    if let Some(previous) = &previous {
        set_active(previous, false);
    }
    // Virtual pools can replace a target descriptor without changing the live target element.
    // Transfer feedback ownership to the new descriptor instead of dropping its active state.
    if remains_active && let Some(current) = inner.targets.get(&id) {
        set_active(current, true);
    }
    previous
}

fn drag_event_from_layout<T>(
    tree: &crate::layout::LayoutTree,
    positions: &FxHashMap<ElementId, (f32, f32)>,
    source: DragEventSource<T>,
    target: Option<ElementId>,
    phase: DragDropPhase,
    position: (f32, f32),
) -> Result<DragDropEvent<T>> {
    // No target/committed position is a legitimate absence. A failed live-target lookup is not.
    let target_pos = target.and_then(|id| positions.get(&id).copied());
    let local_position = target_pos.map(|origin| (position.0 - origin.0, position.1 - origin.1));
    let target_size = target.map(|id| tree.size(id)).transpose()?;
    Ok(drag_event(
        phase,
        source,
        target,
        position,
        local_position,
        target_size,
    ))
}

fn drag_event<T>(
    phase: DragDropPhase,
    source: DragEventSource<T>,
    target: Option<ElementId>,
    position: (f32, f32),
    local_position: Option<(f32, f32)>,
    target_size: Option<(f32, f32)>,
) -> DragDropEvent<T> {
    DragDropEvent {
        phase,
        payload: source.payload,
        source: source.source,
        target,
        position,
        grab_offset: source.grab_offset,
        local_position,
        target_size,
    }
}

fn notify_source_failed<T>(session: &DragSession<T>, position: (f32, f32)) -> Result<()> {
    if let Some(callback) = &session.source_callback {
        callback(&drag_event(
            DragDropPhase::Failed,
            session.event_source(),
            None,
            position,
            None,
            None,
        ))?;
    }
    Ok(())
}

fn notify_cancellation_callbacks<T>(
    target_callback: Option<&DragCallback<T>>,
    left_event: Option<&DragDropEvent<T>>,
    source_callback: Option<&DragCallback<T>>,
    source_event: &DragDropEvent<T>,
) -> Result<()> {
    let mut errors = crate::errors::TeardownErrors::default();
    if let (Some(callback), Some(event)) = (target_callback, left_event) {
        errors.record(callback(event));
    }
    if let Some(callback) = source_callback {
        errors.record(callback(source_event));
    }
    errors.finish_anyhow()
}

fn resolve_target_from_path<T>(
    hit_path: &[ElementId],
    targets: &FxHashMap<ElementId, RegisteredTarget<T>>,
    payload: &T,
    source: ElementId,
    is_enabled: impl Fn(ElementId) -> bool,
) -> Option<ElementId> {
    let mut best: Option<(ElementId, i32)> = None;
    for id in hit_path {
        let Some(target) = targets.get(id) else {
            continue;
        };
        if !is_enabled(*id)
            || (!target.allow_self && *id == source)
            || !(target.accepts)(payload, source)
        {
            continue;
        }
        // The path is leaf-to-root, so equal priority deliberately preserves the first (deepest,
        // frontmost) target. Explicit priority is the only way an ancestor can override it.
        if best.is_none_or(|(_, priority)| target.priority > priority) {
            best = Some((*id, target.priority));
        }
    }
    best.map(|(id, _)| id)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod notification_tests;

#[cfg(test)]
mod geometry_tests;
