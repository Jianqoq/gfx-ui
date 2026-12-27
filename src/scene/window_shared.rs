//! Window/tree-local typed resources. Public handles are weak; no process-global ownership.
use crate::{build::BuildContext, layout::LayoutTreeScope};
use rustc_hash::FxHashMap;
use std::{
    any::{Any, TypeId},
    rc::{Rc, Weak},
};
#[derive(Default)]
pub(crate) struct WindowShared {
    scopes: Vec<ScopeResources>,
}
struct ScopeResources {
    scope: LayoutTreeScope,
    values: FxHashMap<TypeId, Box<dyn Any>>,
}

impl WindowShared {
    pub(crate) fn existing<T: 'static>(&self, scope: &LayoutTreeScope) -> Option<Rc<T>> {
        self.scopes
            .iter()
            .find(|current| &current.scope == scope)?
            .values
            .get(&TypeId::of::<T>())?
            .downcast_ref::<Rc<T>>()
            .cloned()
    }

    pub fn get<T: 'static>(
        &mut self,
        scope: &LayoutTreeScope,
        create: impl FnOnce() -> T,
    ) -> Weak<T> {
        let index = self
            .scopes
            .iter()
            .position(|current| &current.scope == scope)
            .unwrap_or_else(|| {
                self.scopes.push(ScopeResources {
                    scope: scope.clone(),
                    values: FxHashMap::default(),
                });
                self.scopes.len() - 1
            });
        let values = &mut self.scopes[index].values;
        if let Some(value) = values.get(&TypeId::of::<T>()) {
            return Rc::downgrade(
                value
                    .downcast_ref::<Rc<T>>()
                    .expect("TypeId-keyed window resource"),
            );
        }
        let value = Rc::new(create());
        let weak = Rc::downgrade(&value);
        values.insert(TypeId::of::<T>(), Box::new(value));
        weak
    }
}
impl BuildContext<'_> {
    /// Obtain typed state shared by this native window/tree. Creation runs once per T and scope.
    /// The Scene owns the value; retained weak handles do not keep it alive after window teardown.
    /// Explicitly upgrading/retaining an Rc takes ordinary shared ownership. This state is not
    /// rolled back with an individual dynamic candidate; candidate registrations need owner leases.
    pub fn window_shared<T: 'static>(&mut self, create: impl FnOnce() -> T) -> Weak<T> {
        self.scene.window_shared.get(self.tree.scope(), create)
    }
}
