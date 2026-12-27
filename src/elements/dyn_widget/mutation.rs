use super::adapter::ErasedWidget;
use super::*;

static NEXT_DYN_HOST_TOKEN: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_host_token() -> std::result::Result<u64, DynMutationError> {
    NEXT_DYN_HOST_TOKEN
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_| DynMutationError::new("dynamic host ID capacity exhausted"))
}

/// Opaque stable handle for one child reservation or mounted child.
///
/// An ID belongs to exactly one dynamic host. It stays stable across sibling reorders, becomes
/// stale after removal or replacement, and a successful replacement returns a different ID.
/// IDs are not sibling indices, global [`ElementId`] values, or reconciliation keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DynChildId {
    pub(super) host: u64,
    pub(super) slot: u32,
    pub(super) generation: u64,
}

/// Cloneable error summary retained by mutation tickets.
///
/// Application error routing retains the original error and source chain; tickets retain the
/// phase, optional element ID, and display message so callers can inspect completion later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynMutationError {
    phase: DynMutationPhase,
    element_id: Option<ElementId>,
    message: Arc<str>,
}

impl DynMutationError {
    pub(super) fn new(error: impl fmt::Display) -> Self {
        Self {
            phase: DynMutationPhase::Queue,
            element_id: None,
            message: Arc::from(error.to_string()),
        }
    }

    pub(super) fn from_app_error(phase: DynMutationPhase, error: &crate::errors::AppError) -> Self {
        Self {
            phase,
            element_id: error.element_id(),
            message: Arc::from(error.to_string()),
        }
    }

    /// Mutation stage which produced this error.
    pub fn phase(&self) -> DynMutationPhase {
        self.phase
    }

    /// Element associated with the original application error, when available.
    pub fn element_id(&self) -> Option<ElementId> {
        self.element_id
    }
}

impl fmt::Display for DynMutationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DynMutationError {}

/// Stage in which a queued mutation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynMutationPhase {
    Queue,
    Prepare,
    Commit,
    Cleanup,
}

/// Observable completion state of a queued dynamic mutation batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DynMutationOutcome {
    Pending,
    Committed {
        live_ids: Vec<DynChildId>,
        cleanup_errors: Vec<DynMutationError>,
    },
    Rejected {
        error: DynMutationError,
    },
}

type TicketCallback = Box<dyn FnOnce(&DynMutationOutcome)>;

struct TicketState {
    outcome: DynMutationOutcome,
    callbacks: Vec<TicketCallback>,
}

/// Non-blocking receipt for a queued mutation batch.
///
/// A new ticket is [`DynMutationOutcome::Pending`]. A successful structural commit produces
/// [`DynMutationOutcome::Committed`], even if failure-total retirement reports cleanup errors.
/// A prepare or attach failure produces [`DynMutationOutcome::Rejected`] and permanently
/// invalidates every reservation while leaving the previously committed tree intact.
///
/// Completion callbacks run on the owning UI thread. Mutations submitted by a completion callback
/// are intentionally deferred to the next window-wide mutation snapshot.
#[derive(Clone)]
pub struct DynMutationTicket {
    state: Rc<RefCell<TicketState>>,
    reserved_ids: Rc<[DynChildId]>,
}

impl fmt::Debug for DynMutationTicket {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DynMutationTicket")
            .field("reserved_ids", &self.reserved_ids)
            .field("outcome", &self.outcome())
            .finish()
    }
}

impl DynMutationTicket {
    fn pending(reserved_ids: Vec<DynChildId>) -> Self {
        Self {
            state: Rc::new(RefCell::new(TicketState {
                outcome: DynMutationOutcome::Pending,
                callbacks: Vec::new(),
            })),
            reserved_ids: reserved_ids.into(),
        }
    }

    /// IDs reserved synchronously when the batch was constructed.
    pub fn reserved_ids(&self) -> &[DynChildId] {
        &self.reserved_ids
    }

    /// Return a clone of the current non-blocking completion state.
    pub fn outcome(&self) -> DynMutationOutcome {
        self.state.borrow().outcome.clone()
    }

    /// Run `callback` on completion, or immediately when this ticket has already completed.
    pub fn on_complete(&self, callback: impl FnOnce(&DynMutationOutcome) + 'static) {
        let outcome = {
            let mut state = self.state.borrow_mut();
            if matches!(state.outcome, DynMutationOutcome::Pending) {
                state.callbacks.push(Box::new(callback));
                return;
            }
            state.outcome.clone()
        };
        callback(&outcome);
    }

    pub(super) fn complete(&self, outcome: DynMutationOutcome) {
        let callbacks = {
            let mut state = self.state.borrow_mut();
            debug_assert!(matches!(state.outcome, DynMutationOutcome::Pending));
            state.outcome = outcome.clone();
            std::mem::take(&mut state.callbacks)
        };
        for callback in callbacks {
            callback(&outcome);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HostKind {
    Slot,
    Children,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IdState {
    Vacant,
    Local,
    Queued,
    Live,
}

#[derive(Clone, Copy, Debug)]
struct IdEntry {
    generation: u64,
    state: IdState,
}

#[derive(Default)]
pub(super) struct IdAllocator {
    entries: Vec<IdEntry>,
    free: Vec<u32>,
}

impl IdAllocator {
    fn reserve(&mut self, host: u64) -> std::result::Result<DynChildId, DynMutationError> {
        let slot = if let Some(slot) = self.free.pop() {
            slot
        } else {
            let slot = u32::try_from(self.entries.len())
                .map_err(|_| DynMutationError::new("dynamic child ID capacity exhausted"))?;
            self.entries.push(IdEntry {
                generation: 0,
                state: IdState::Vacant,
            });
            slot
        };
        let entry = &mut self.entries[slot as usize];
        debug_assert_eq!(entry.state, IdState::Vacant);
        entry.state = IdState::Local;
        Ok(DynChildId {
            host,
            slot,
            generation: entry.generation,
        })
    }

    pub(super) fn validate(
        &self,
        id: DynChildId,
        host: u64,
    ) -> std::result::Result<IdState, DynMutationError> {
        if id.host != host {
            return Err(DynMutationError::new(
                "dynamic child ID belongs to a different host",
            ));
        }
        let Some(entry) = self.entries.get(id.slot as usize) else {
            return Err(DynMutationError::new("dynamic child ID is unknown"));
        };
        if entry.generation != id.generation || entry.state == IdState::Vacant {
            return Err(DynMutationError::new("dynamic child ID is stale"));
        }
        Ok(entry.state)
    }

    pub(super) fn mark_live(&mut self, id: DynChildId, host: u64) {
        debug_assert_eq!(self.validate(id, host), Ok(IdState::Queued));
        self.entries[id.slot as usize].state = IdState::Live;
    }

    fn mark_queued(&mut self, id: DynChildId, host: u64) {
        debug_assert_eq!(self.validate(id, host), Ok(IdState::Local));
        self.entries[id.slot as usize].state = IdState::Queued;
    }

    pub(super) fn invalidate(&mut self, id: DynChildId, host: u64) {
        if self.validate(id, host).is_err() {
            return;
        }
        let entry = &mut self.entries[id.slot as usize];
        entry.state = IdState::Vacant;
        if let Some(generation) = entry.generation.checked_add(1) {
            entry.generation = generation;
            self.free.push(id.slot);
        }
    }
}

pub(super) enum DynFactoryError {
    Build(crate::errors::AppError),
    Setup {
        error: crate::errors::AppError,
        widget: Box<dyn ErasedWidget>,
    },
}

pub(super) type DynFactory = Box<
    dyn for<'a> FnOnce(
        &mut BuildContext<'a>,
    ) -> std::result::Result<Box<dyn ErasedWidget>, DynFactoryError>,
>;

pub(super) enum MutationOp {
    Insert {
        index: Option<usize>,
        id: DynChildId,
        factory: DynFactory,
    },
    Move {
        id: DynChildId,
        index: usize,
    },
    Replace {
        old: DynChildId,
        new: DynChildId,
        factory: DynFactory,
    },
    Remove(DynChildId),
    Clear,
    Set {
        id: DynChildId,
        factory: DynFactory,
    },
}

pub(super) struct QueuedBatch {
    pub(super) ops: Vec<MutationOp>,
    pub(super) reservations: Vec<DynChildId>,
    pub(super) ticket: DynMutationTicket,
    pub(super) submitted_epoch: u64,
}

pub(super) struct QueueState {
    pub(super) host: u64,
    pub(super) kind: HostKind,
    pub(super) allocator: IdAllocator,
    pub(super) queued: VecDeque<QueuedBatch>,
    pub(super) redraw_signal: Weak<Cell<bool>>,
    pub(super) mutation_epoch: Weak<Cell<u64>>,
    pub(super) pending_mutations: Weak<Cell<usize>>,
    pub(super) submission_generation: Weak<Cell<u64>>,
    pub(super) alive: bool,
}

impl QueueState {
    pub(super) fn retire_pending_batches(&self, count: usize) {
        if count == 0 {
            return;
        }
        let Some(pending) = self.pending_mutations.upgrade() else {
            return;
        };
        let remaining = pending
            .get()
            .checked_sub(count)
            .expect("dynamic mutation pending count must match queued batches");
        pending.set(remaining);
    }
}

/// Explicit group of mutations prepared and structurally committed together.
///
/// Operations are interpreted in call order against the batch's evolving child order. Every
/// candidate mount is prepared before one structural commit; a prepare/attach failure leaves the
/// old committed tree unchanged. A standalone handle method creates a one-operation batch.
/// IDs returned while the batch is unsubmitted are tentative and may be referenced only inside
/// that batch. Submission reserves them for ordered queued dependencies; dropping an unsubmitted
/// batch permanently invalidates them.
pub struct DynMutationBatch {
    state: Weak<RefCell<QueueState>>,
    host: u64,
    kind: HostKind,
    pub(super) ops: Vec<MutationOp>,
    pub(super) reservations: Vec<DynChildId>,
    pub(super) reservation_set: FxHashSet<DynChildId>,
    submitted: bool,
}

impl fmt::Debug for DynMutationBatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DynMutationBatch")
            .field("host", &self.host)
            .field("operation_count", &self.ops.len())
            .field("reservations", &self.reservations)
            .finish()
    }
}

impl DynMutationBatch {
    fn new(state: &Rc<RefCell<QueueState>>) -> Self {
        let state_ref = state.borrow();
        Self {
            state: Rc::downgrade(state),
            host: state_ref.host,
            kind: state_ref.kind,
            ops: Vec::new(),
            reservations: Vec::new(),
            reservation_set: FxHashSet::default(),
            submitted: false,
        }
    }

    fn queue_state(&self) -> std::result::Result<Rc<RefCell<QueueState>>, DynMutationError> {
        let state = self
            .state
            .upgrade()
            .ok_or_else(|| DynMutationError::new("dynamic host has been dropped"))?;
        if !state.borrow().alive {
            return Err(DynMutationError::new("dynamic host has been dropped"));
        }
        Ok(state)
    }

    fn reserve_new_child(&mut self) -> std::result::Result<DynChildId, DynMutationError> {
        if self.kind == HostKind::Slot && !self.reservations.is_empty() {
            return Err(DynMutationError::new(
                "DynSlot may prepare only one new child in a mutation batch",
            ));
        }
        let state = self.queue_state()?;
        let id = state.borrow_mut().allocator.reserve(self.host)?;
        self.reservations.push(id);
        let inserted = self.reservation_set.insert(id);
        debug_assert!(inserted, "fresh dynamic reservation must be unique");
        Ok(id)
    }

    fn validate_reference(&self, id: DynChildId) -> std::result::Result<(), DynMutationError> {
        let state = self.queue_state()?;
        let id_state = state.borrow().allocator.validate(id, self.host)?;
        if id_state == IdState::Local && !self.reservation_set.contains(&id) {
            return Err(DynMutationError::new(
                "dynamic child ID belongs to an unsubmitted mutation batch",
            ));
        }
        Ok(())
    }

    fn ensure_not_own_reservation(
        &self,
        id: DynChildId,
    ) -> std::result::Result<(), DynMutationError> {
        if self.reservation_set.contains(&id) {
            Err(DynMutationError::new(
                "a batch may move, but may not remove or replace its own reserved child",
            ))
        } else {
            Ok(())
        }
    }

    fn ensure_kind(&self, expected: HostKind) -> std::result::Result<(), DynMutationError> {
        if self.kind == expected {
            Ok(())
        } else {
            Err(DynMutationError::new(match expected {
                HostKind::Slot => "this mutation is only valid for DynSlot",
                HostKind::Children => "this mutation is only valid for DynChildren",
            }))
        }
    }

    /// Reserve and append a default-built widget to a [`DynChildren`] batch.
    pub fn push<W>(&mut self) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        self.ensure_kind(HostKind::Children)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Insert {
            index: None,
            id,
            factory: widget_factory::<W>(),
        });
        Ok(id)
    }

    /// Reserve and append a widget configured by an owned setup closure.
    ///
    /// Setup is executed later on the owning UI thread after `W::build`. Captures must therefore
    /// be owned (`'static`); borrowed [`crate::build::WidgetInit::Args`] cannot be queued. To keep
    /// rejection atomic, setup may configure only the new candidate widget and candidate-owned
    /// resources. It must not mutate committed widgets, the keymap, application-global state, or
    /// external state, which are outside the candidate rollback boundary.
    pub fn push_with<W, F>(&mut self, setup: F) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        self.ensure_kind(HostKind::Children)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Insert {
            index: None,
            id,
            factory: widget_factory_with::<W, F>(setup),
        });
        Ok(id)
    }

    /// Reserve and insert a default-built widget at `index` in the evolving batch order.
    ///
    /// Valid insertion indices are `0..=len`; bounds are checked in the safe phase.
    pub fn insert<W>(&mut self, index: usize) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        self.ensure_kind(HostKind::Children)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Insert {
            index: Some(index),
            id,
            factory: widget_factory::<W>(),
        });
        Ok(id)
    }

    /// Insert a configured widget at `index`; setup follows [`Self::push_with`] purity rules.
    pub fn insert_with<W, F>(
        &mut self,
        index: usize,
        setup: F,
    ) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        self.ensure_kind(HostKind::Children)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Insert {
            index: Some(index),
            id,
            factory: widget_factory_with::<W, F>(setup),
        });
        Ok(id)
    }

    /// Move `id` to `index`, measured after removing it from the evolving batch order.
    pub fn move_child(
        &mut self,
        id: DynChildId,
        index: usize,
    ) -> std::result::Result<(), DynMutationError> {
        self.ensure_kind(HostKind::Children)?;
        self.validate_reference(id)?;
        self.ops.push(MutationOp::Move { id, index });
        Ok(())
    }

    /// Replace `old` in place and reserve the replacement's new ID.
    pub fn replace<W>(
        &mut self,
        old: DynChildId,
    ) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        self.validate_reference(old)?;
        self.ensure_not_own_reservation(old)?;
        let new = self.reserve_new_child()?;
        self.ops.push(MutationOp::Replace {
            old,
            new,
            factory: widget_factory::<W>(),
        });
        Ok(new)
    }

    /// Replace `old` with a configured widget; setup follows [`Self::push_with`] purity rules.
    pub fn replace_with<W, F>(
        &mut self,
        old: DynChildId,
        setup: F,
    ) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        self.validate_reference(old)?;
        self.ensure_not_own_reservation(old)?;
        let new = self.reserve_new_child()?;
        self.ops.push(MutationOp::Replace {
            old,
            new,
            factory: widget_factory_with::<W, F>(setup),
        });
        Ok(new)
    }

    /// Remove `id` when the batch commits.
    pub fn remove(&mut self, id: DynChildId) -> std::result::Result<(), DynMutationError> {
        self.validate_reference(id)?;
        self.ensure_not_own_reservation(id)?;
        self.ops.push(MutationOp::Remove(id));
        Ok(())
    }

    /// Remove every committed child. Call this before preparing new children in the same batch.
    pub fn clear(&mut self) -> std::result::Result<(), DynMutationError> {
        if !self.reservations.is_empty() {
            return Err(DynMutationError::new(
                "clear must precede insertions in the same mutation batch",
            ));
        }
        self.ops.push(MutationOp::Clear);
        Ok(())
    }

    /// Replace a [`DynSlot`]'s optional child with a default-built widget.
    pub fn set<W>(&mut self) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        self.ensure_kind(HostKind::Slot)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Set {
            id,
            factory: widget_factory::<W>(),
        });
        Ok(id)
    }

    /// Replace a [`DynSlot`]'s child with a configured widget.
    ///
    /// Setup follows [`Self::push_with`] purity and ownership rules.
    pub fn set_with<W, F>(&mut self, setup: F) -> std::result::Result<DynChildId, DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        self.ensure_kind(HostKind::Slot)?;
        let id = self.reserve_new_child()?;
        self.ops.push(MutationOp::Set {
            id,
            factory: widget_factory_with::<W, F>(setup),
        });
        Ok(id)
    }
}

impl Drop for DynMutationBatch {
    fn drop(&mut self) {
        if self.submitted {
            return;
        }
        let Some(state) = self.state.upgrade() else {
            return;
        };
        let mut state = state.borrow_mut();
        for &id in &self.reservations {
            state.allocator.invalidate(id, self.host);
        }
    }
}

fn widget_factory<W>() -> DynFactory
where
    W: FrameWidget + 'static,
{
    Box::new(|context| {
        let widget = W::build(context).map_err(DynFactoryError::Build)?;
        let widget: Box<dyn ErasedWidget> = widget;
        Ok(widget)
    })
}

fn widget_factory_with<W, F>(setup: F) -> DynFactory
where
    W: FrameWidget + 'static,
    F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
{
    Box::new(move |context| {
        let mut widget = W::build(context).map_err(DynFactoryError::Build)?;
        if let Err(error) = setup(&mut widget, context) {
            let widget: Box<dyn ErasedWidget> = widget;
            return Err(DynFactoryError::Setup { error, widget });
        }
        let widget: Box<dyn ErasedWidget> = widget;
        Ok(widget)
    })
}

#[derive(Clone)]
pub(super) struct DynHostHandle {
    pub(super) state: Rc<RefCell<QueueState>>,
}

impl DynHostHandle {
    fn batch(&self) -> DynMutationBatch {
        DynMutationBatch::new(&self.state)
    }

    fn submit(
        &self,
        mut batch: DynMutationBatch,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        if batch.host != self.state.borrow().host || batch.kind != self.state.borrow().kind {
            return Err(DynMutationError::new(
                "mutation batch belongs to a different dynamic host",
            ));
        }
        if batch.ops.is_empty() {
            return Err(DynMutationError::new("mutation batch is empty"));
        }
        let ticket = DynMutationTicket::pending(batch.reservations.clone());
        {
            let mut state = self.state.borrow_mut();
            if !state.alive {
                return Err(DynMutationError::new("dynamic host has been dropped"));
            }
            let submitted_epoch = state
                .mutation_epoch
                .upgrade()
                .ok_or_else(|| DynMutationError::new("dynamic host window has been dropped"))?
                .get();
            let pending = state
                .pending_mutations
                .upgrade()
                .ok_or_else(|| DynMutationError::new("dynamic host window has been dropped"))?;
            let next_pending = pending.get().checked_add(1).ok_or_else(|| {
                DynMutationError::new("dynamic mutation queue capacity exhausted")
            })?;
            let submission_generation = state
                .submission_generation
                .upgrade()
                .ok_or_else(|| DynMutationError::new("dynamic host window has been dropped"))?;
            let next_submission_generation =
                submission_generation.get().checked_add(1).ok_or_else(|| {
                    DynMutationError::new("dynamic mutation submission generation exhausted")
                })?;
            let host = state.host;
            for &id in &batch.reservations {
                state.allocator.mark_queued(id, host);
            }
            state.queued.push_back(QueuedBatch {
                ops: std::mem::take(&mut batch.ops),
                reservations: std::mem::take(&mut batch.reservations),
                ticket: ticket.clone(),
                submitted_epoch,
            });
            pending.set(next_pending);
            submission_generation.set(next_submission_generation);
            if let Some(redraw) = state.redraw_signal.upgrade() {
                redraw.set(true);
            }
        }
        batch.submitted = true;
        Ok(ticket)
    }
}

/// Cloneable UI-thread-local submission handle for [`DynChildren`].
///
/// This handle is intentionally neither `Send` nor `Sync`. Worker tasks should send owned data
/// through the application's waking message proxy, then construct widgets and submit mutations on
/// the window's owning UI thread.
#[derive(Clone)]
pub struct DynChildrenHandle(pub(super) DynHostHandle);

impl DynChildrenHandle {
    /// Presence can revoke a not-yet-committed removal when the same key reopens.
    /// Reservations and queued wake counts retire together; callbacks run outside the queue borrow.
    pub(crate) fn cancel_pending(&self, ticket: &DynMutationTicket) -> bool {
        let batch = {
            let mut state = self.0.state.borrow_mut();
            let Some(index) = state
                .queued
                .iter()
                .position(|batch| Rc::ptr_eq(&batch.ticket.state, &ticket.state))
            else {
                return false;
            };
            let batch = state.queued.remove(index).expect("located queued batch");
            let host = state.host;
            for id in &batch.reservations {
                state.allocator.invalidate(*id, host);
            }
            state.retire_pending_batches(1);
            batch
        };
        batch.ticket.complete(DynMutationOutcome::Rejected {
            error: DynMutationError::new("pending presence mutation was superseded"),
        });
        true
    }
    /// Start an explicit atomic batch owned by this host.
    pub fn batch(&self) -> DynMutationBatch {
        self.0.batch()
    }

    /// Queue a batch for the next eligible window-wide safe mutation phase.
    pub fn submit(
        &self,
        batch: DynMutationBatch,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        self.0.submit(batch)
    }

    /// Queue a default-built child at the end of the committed order.
    pub fn push<W>(&self) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        let mut batch = self.batch();
        let id = batch.push::<W>()?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue an owned, UI-thread setup closure and append its widget.
    pub fn push_with<W, F>(
        &self,
        setup: F,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        let mut batch = self.batch();
        let id = batch.push_with::<W, F>(setup)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue a default-built child at `index`.
    pub fn insert<W>(
        &self,
        index: usize,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        let mut batch = self.batch();
        let id = batch.insert::<W>(index)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue a configured child at `index`.
    pub fn insert_with<W, F>(
        &self,
        index: usize,
        setup: F,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        let mut batch = self.batch();
        let id = batch.insert_with::<W, F>(index, setup)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue an in-place replacement and return its newly reserved ID.
    pub fn replace<W>(
        &self,
        old: DynChildId,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        let mut batch = self.batch();
        let id = batch.replace::<W>(old)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue an in-place configured replacement and return its newly reserved ID.
    pub fn replace_with<W, F>(
        &self,
        old: DynChildId,
        setup: F,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        let mut batch = self.batch();
        let id = batch.replace_with::<W, F>(old, setup)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue removal of one mounted child.
    pub fn remove(
        &self,
        id: DynChildId,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        let mut batch = self.batch();
        batch.remove(id)?;
        self.submit(batch)
    }

    /// Queue a stable-ID reorder. `index` is measured after removing `id`.
    pub fn move_child(
        &self,
        id: DynChildId,
        index: usize,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        let mut batch = self.batch();
        batch.move_child(id, index)?;
        self.submit(batch)
    }

    /// Queue removal of every mounted child.
    pub fn clear(&self) -> std::result::Result<DynMutationTicket, DynMutationError> {
        let mut batch = self.batch();
        batch.clear()?;
        self.submit(batch)
    }
}

/// Cloneable UI-thread-local submission handle for [`DynSlot`].
///
/// Like [`DynChildrenHandle`], it is intentionally neither `Send` nor `Sync`.
#[derive(Clone)]
pub struct DynSlotHandle(pub(super) DynHostHandle);

impl DynSlotHandle {
    /// Start an explicit atomic batch owned by this slot.
    pub fn batch(&self) -> DynMutationBatch {
        self.0.batch()
    }

    /// Queue a batch for the next eligible window-wide safe mutation phase.
    pub fn submit(
        &self,
        batch: DynMutationBatch,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        self.0.submit(batch)
    }

    /// Queue replacement of the optional child with a default-built widget.
    pub fn set<W>(&self) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        let mut batch = self.batch();
        let id = batch.set::<W>()?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue replacement of the optional child with a configured widget.
    pub fn set_with<W, F>(
        &self,
        setup: F,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        let mut batch = self.batch();
        let id = batch.set_with::<W, F>(setup)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue replacement of the specifically addressed mounted child.
    pub fn replace<W>(
        &self,
        old: DynChildId,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
    {
        let mut batch = self.batch();
        let id = batch.replace::<W>(old)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue a configured replacement of the specifically addressed mounted child.
    pub fn replace_with<W, F>(
        &self,
        old: DynChildId,
        setup: F,
    ) -> std::result::Result<(DynChildId, DynMutationTicket), DynMutationError>
    where
        W: FrameWidget + 'static,
        F: for<'a> FnOnce(&mut Box<W>, &mut BuildContext<'a>) -> Result<()> + 'static,
    {
        let mut batch = self.batch();
        let id = batch.replace_with::<W, F>(old, setup)?;
        Ok((id, self.submit(batch)?))
    }

    /// Queue removal of the specifically addressed mounted child.
    pub fn remove(
        &self,
        id: DynChildId,
    ) -> std::result::Result<DynMutationTicket, DynMutationError> {
        let mut batch = self.batch();
        batch.remove(id)?;
        self.submit(batch)
    }

    /// Queue removal of the slot's optional child.
    pub fn clear(&self) -> std::result::Result<DynMutationTicket, DynMutationError> {
        let mut batch = self.batch();
        batch.clear()?;
        self.submit(batch)
    }
}
