//! Reactive value primitives used by element properties.
//!
//! The model has three layers:
//!
//! - [`StateCell`] / [`State`] are user-owned reactive state sources. A theme
//!   color, input text, or app value usually lives here.
//! - [`DerivedCell`] / [`Derived`] are computed state values that stay in sync
//!   by watching one or more source states.
//! - [`VariableCell`] / [`Variable`] are element-owned property values. A rect's
//!   background color or a text element's content usually stores one of these.
//!
//! When an element property is bound to state, the property stores both:
//!
//! - an `Rc` pointing at the state's current value, so rendering can read it
//!   cheaply;
//! - a `Subscription` handle, so rebinding the property can unsubscribe from
//!   the old state before subscribing to the new one.
//!
//! This means code such as `rect.color(&theme.bg_primary)` will redraw when
//! `theme.bg_primary.set(...)` runs. If the same property later switches to
//! `rect.color(&theme.bg_secondary)`, it stops listening to `bg_primary`.

mod batch;
mod checked;
mod collection;
mod derived;
mod live_cell;
mod state;
mod subscription;
mod variable;
mod watch;

pub use batch::batch;
pub(crate) use batch::{defer_flag_reset, is_batch_flushing};
pub use checked::{CheckedDerived, CheckedDerivedCell};
pub use collection::{KeyedList, ListChange, ListEdit, ListError, ListModel, ListPatch, RowToken};
pub use derived::{Derived, DerivedCell};
pub(crate) use live_cell::LiveCell;
pub use state::{State, StateCell};
pub(crate) use subscription::Subscription;
pub use variable::{VarArg, VarCellArg, Variable, VariableCell};
pub use watch::{Dependency, WatchHandle};

#[cfg(test)]
mod tests;
