//! One owner/revision/resource contract for window input observers; dispatch does not allocate.
use super::*;
pub(crate) trait Family: Clone + 'static {
    type Event<'a>: Copy;
    const NAME: &'static str;
}
#[derive(Clone)]
pub(crate) struct Moves;
impl Family for Moves {
    type Event<'a> = super::WindowPointer<'a>;
    const NAME: &'static str = "pointer";
}
#[derive(Clone)]
pub(crate) struct Buttons;
impl Family for Buttons {
    type Event<'a> = super::PointerButtonEvent<'a>;
    const NAME: &'static str = "pointer";
}
#[derive(Clone)]
pub(crate) struct Keys;
impl Family for Keys {
    type Event<'a> = super::WindowKeyEvent<'a>;
    const NAME: &'static str = "keyboard";
}
#[derive(Clone)]
pub(crate) struct Touches;
impl Family for Touches {
    type Event<'a> = crate::interaction::WindowTouch<'a>;
    const NAME: &'static str = "touch";
}
type Callback<F> = Rc<dyn for<'a> Fn(<F as Family>::Event<'a>) -> anyhow::Result<()>>;
#[derive(Clone)]
pub(super) struct Entry<F: Family> {
    state: Rc<State<F>>,
    revision: u64,
}
type Registry<F> = RefCell<Rc<Vec<Entry<F>>>>;
struct State<F: Family> {
    owner: ElementId,
    alive: Cell<bool>,
    enabled: Cell<bool>,
    revision: Cell<u64>,
    registry: Weak<Registry<F>>,
    callback: Weak<RefCell<Option<Callback<F>>>>,
}
/// Disabled initially. Delivery follows the registered event phase.
/// Retaining a handle cannot retain callbacks or install a hit surface.
#[derive(Clone)]
pub(crate) struct Observer<F: Family>(Rc<State<F>>);
impl<F: Family> Observer<F> {
    pub fn is_alive(&self) -> bool {
        self.0.alive.get()
            && self.0.registry.strong_count() != 0
            && self.0.callback.strong_count() != 0
    }
    pub fn is_enabled(&self) -> bool {
        self.is_alive() && self.0.enabled.get()
    }
    pub fn set_enabled(&self, enabled: bool) -> bool {
        if !self.is_alive() {
            return false;
        }
        if self.0.enabled.replace(enabled) == enabled {
            return true;
        }
        let revision = self.0.revision.get().wrapping_add(1);
        self.0.revision.set(revision);
        let Some(registry) = self.0.registry.upgrade() else {
            return false;
        };
        let mut registry = registry.borrow_mut();
        let entries = Rc::make_mut(&mut registry);
        if enabled {
            entries.push(Entry {
                state: self.0.clone(),
                revision,
            });
        } else {
            entries.retain(|entry| !Rc::ptr_eq(&entry.state, &self.0));
        }
        true
    }
    fn retire(&self) {
        self.set_enabled(false);
        self.0.alive.set(false);
        if let Some(slot) = self.0.callback.upgrade() {
            let callback = slot.borrow_mut().take();
            drop(callback);
        }
    }
}
pub(crate) struct Owner<F: Family> {
    pub(super) handle: Observer<F>,
    _callback: Rc<RefCell<Option<Callback<F>>>>,
}
impl<F: Family> Drop for Owner<F> {
    fn drop(&mut self) {
        self.handle.retire();
    }
}
pub(crate) struct Observers<F: Family>(pub(super) Rc<Registry<F>>);
impl<F: Family> Default for Observers<F> {
    fn default() -> Self {
        Self(Rc::default())
    }
}
impl<F: Family> Observers<F> {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
    pub(crate) fn register(
        &self,
        owner: ElementId,
        callback: impl for<'a> Fn(F::Event<'a>) -> anyhow::Result<()> + 'static,
    ) -> Owner<F> {
        let callback: Rc<RefCell<Option<Callback<F>>>> =
            Rc::new(RefCell::new(Some(Rc::new(callback))));
        let handle = Observer(Rc::new(State {
            owner,
            alive: Cell::new(true),
            enabled: Cell::new(false),
            revision: Cell::new(0),
            registry: Rc::downgrade(&self.0),
            callback: Rc::downgrade(&callback),
        }));
        Owner {
            handle,
            _callback: callback,
        }
    }
    pub(crate) fn notify(
        &self,
        event: F::Event<'_>,
        available: impl Fn(ElementId) -> bool,
    ) -> crate::errors::Result<()> {
        // One Rc clone, no per-move list allocation. Only enable/disable during dispatch copies the list.
        let entries = self.0.borrow().clone();
        let mut errors = TeardownErrors::default();
        for entry in entries.iter() {
            let state = &entry.state;
            if !state.alive.get()
                || !state.enabled.get()
                || state.revision.get() != entry.revision
                || !available(state.owner)
            {
                continue;
            }
            let result = catch_unwind(AssertUnwindSafe(|| {
                let callback = state
                    .callback
                    .upgrade()
                    .and_then(|slot| slot.borrow().clone());
                if let Some(callback) = callback {
                    callback(event)
                } else {
                    Ok(())
                }
            }));
            let result = match result {
                Ok(result) => result.map_err(|error| {
                    error.context(format!("{} observer for {:?}", F::NAME, state.owner))
                }),
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("non-string panic");
                    Err(anyhow::anyhow!(
                        "{} observer for {:?} panicked: {message}",
                        F::NAME,
                        state.owner
                    ))
                }
            };
            errors.record(result);
        }
        errors.finish()
    }
}
