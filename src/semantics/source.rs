use std::rc::Rc;

use crate::{
    ids::ElementId,
    var::{Derived, DerivedCell, State, StateCell},
};

use super::{AutomationValue, SemanticNodeRef};

/// Ordered logical children of a composite control, backed by real widget lifetimes.
#[derive(Clone)]
pub struct SemanticChildren(Rc<dyn Fn() -> Vec<SemanticNodeRef>>);
impl SemanticChildren {
    pub fn computed(read: impl Fn() -> Vec<SemanticNodeRef> + 'static) -> Self {
        Self(Rc::new(read))
    }
    pub(crate) fn read(&self) -> Vec<SemanticNodeRef> {
        (self.0)()
    }
}
impl From<Vec<SemanticNodeRef>> for SemanticChildren {
    fn from(value: Vec<SemanticNodeRef>) -> Self {
        Self::computed(move || value.clone())
    }
}
impl<const N: usize> From<[SemanticNodeRef; N]> for SemanticChildren {
    fn from(value: [SemanticNodeRef; N]) -> Self {
        value.to_vec().into()
    }
}

/// A static or computed semantic relationship target.
#[derive(Clone)]
pub struct SemanticTarget(Rc<dyn Fn() -> Option<ElementId>>);

impl SemanticTarget {
    pub fn computed(read: impl Fn() -> Option<ElementId> + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> Option<ElementId> {
        (self.0)()
    }
}

impl From<ElementId> for SemanticTarget {
    fn from(value: ElementId) -> Self {
        Self::computed(move || Some(value))
    }
}

impl From<&StateCell<Option<ElementId>>> for SemanticTarget {
    fn from(value: &StateCell<Option<ElementId>>) -> Self {
        let value = value.get();
        Self::computed(move || value.get())
    }
}

impl From<&DerivedCell<Option<ElementId>>> for SemanticTarget {
    fn from(value: &DerivedCell<Option<ElementId>>) -> Self {
        value.as_state().into()
    }
}

/// An ordered, static or computed collection of semantic relationship targets.
#[derive(Clone)]
pub struct SemanticTargets(Rc<dyn Fn() -> Vec<ElementId>>);
impl SemanticTargets {
    pub fn computed(read: impl Fn() -> Vec<ElementId> + 'static) -> Self {
        Self(Rc::new(read))
    }
    pub(crate) fn read(&self) -> Vec<ElementId> {
        (self.0)()
    }
}
impl From<Vec<ElementId>> for SemanticTargets {
    fn from(value: Vec<ElementId>) -> Self {
        Self::computed(move || value.clone())
    }
}
impl<const N: usize> From<[ElementId; N]> for SemanticTargets {
    fn from(value: [ElementId; N]) -> Self {
        value.to_vec().into()
    }
}
impl From<&State<Vec<ElementId>>> for SemanticTargets {
    fn from(value: &State<Vec<ElementId>>) -> Self {
        let value = value.clone();
        Self::computed(move || value.get_ref().clone())
    }
}
impl From<&Derived<Vec<ElementId>>> for SemanticTargets {
    fn from(value: &Derived<Vec<ElementId>>) -> Self {
        value.as_state().into()
    }
}

/// A static or computed collection item count.
#[derive(Clone)]
pub struct SemanticCount(Rc<dyn Fn() -> usize>);

impl SemanticCount {
    pub fn computed(read: impl Fn() -> usize + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> usize {
        (self.0)()
    }
}

impl From<usize> for SemanticCount {
    fn from(value: usize) -> Self {
        Self::computed(move || value)
    }
}

impl From<&StateCell<usize>> for SemanticCount {
    fn from(value: &StateCell<usize>) -> Self {
        let value = value.get();
        Self::computed(move || value.get())
    }
}

impl From<&DerivedCell<usize>> for SemanticCount {
    fn from(value: &DerivedCell<usize>) -> Self {
        value.as_state().into()
    }
}

/// A static or computed semantic string.
#[derive(Clone)]
pub struct SemanticText(Rc<dyn Fn() -> String>);

impl SemanticText {
    pub fn computed(read: impl Fn() -> String + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> String {
        (self.0)()
    }
}

impl From<String> for SemanticText {
    fn from(value: String) -> Self {
        Self::computed(move || value.clone())
    }
}

impl From<&str> for SemanticText {
    fn from(value: &str) -> Self {
        value.to_string().into()
    }
}

impl From<&State<String>> for SemanticText {
    fn from(value: &State<String>) -> Self {
        let value = value.clone();
        Self::computed(move || value.get_ref().clone())
    }
}

impl From<&Derived<String>> for SemanticText {
    fn from(value: &Derived<String>) -> Self {
        value.as_state().into()
    }
}

/// A static or computed semantic boolean.
#[derive(Clone)]
pub struct SemanticBool(Rc<dyn Fn() -> bool>);

impl SemanticBool {
    pub fn computed(read: impl Fn() -> bool + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> bool {
        (self.0)()
    }
}

impl From<bool> for SemanticBool {
    fn from(value: bool) -> Self {
        Self::computed(move || value)
    }
}

impl From<&StateCell<bool>> for SemanticBool {
    fn from(value: &StateCell<bool>) -> Self {
        let value = value.get();
        Self::computed(move || value.get())
    }
}

impl From<&DerivedCell<bool>> for SemanticBool {
    fn from(value: &DerivedCell<bool>) -> Self {
        value.as_state().into()
    }
}

/// A static or computed text/number value.
#[derive(Clone)]
pub struct SemanticValue(Rc<dyn Fn() -> AutomationValue>);

impl SemanticValue {
    pub fn computed(read: impl Fn() -> AutomationValue + 'static) -> Self {
        Self(Rc::new(read))
    }

    pub(crate) fn read(&self) -> AutomationValue {
        (self.0)()
    }
}

impl From<String> for SemanticValue {
    fn from(value: String) -> Self {
        Self::computed(move || AutomationValue::Text(value.clone()))
    }
}

impl From<&str> for SemanticValue {
    fn from(value: &str) -> Self {
        value.to_string().into()
    }
}

impl From<&State<String>> for SemanticValue {
    fn from(value: &State<String>) -> Self {
        let value = value.clone();
        Self::computed(move || AutomationValue::Text(value.get_ref().clone()))
    }
}

impl From<&Derived<String>> for SemanticValue {
    fn from(value: &Derived<String>) -> Self {
        value.as_state().into()
    }
}

macro_rules! impl_numeric_semantic_value {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl From<$ty> for SemanticValue {
                fn from(value: $ty) -> Self {
                    Self::computed(move || AutomationValue::Number(value as f64))
                }
            }

            impl From<&StateCell<$ty>> for SemanticValue {
                fn from(value: &StateCell<$ty>) -> Self {
                    let value = value.get();
                    Self::computed(move || AutomationValue::Number(value.get() as f64))
                }
            }

            impl From<&DerivedCell<$ty>> for SemanticValue {
                fn from(value: &DerivedCell<$ty>) -> Self {
                    value.as_state().into()
                }
            }
        )+
    };
}

impl_numeric_semantic_value!(f32, f64, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_read_live_reactive_values() {
        let checked = StateCell::new(false);
        let value = StateCell::new(0.25_f32);
        let text = State::new(String::from("old"));
        let count = Rc::new(std::cell::Cell::new(2));
        let target = StateCell::new(None);
        let checked_source = SemanticBool::from(&checked);
        let value_source = SemanticValue::from(&value);
        let text_source = SemanticText::from(&text);
        let count_source = SemanticCount::computed({
            let count = Rc::clone(&count);
            move || count.get()
        });
        let target_source = SemanticTarget::from(&target);

        checked.set(true);
        value.set(0.75);
        text.set(String::from("new"));
        count.set(4);
        target.set(Some(ElementId::new(9)));

        assert!(checked_source.read());
        assert_eq!(value_source.read(), AutomationValue::Number(0.75));
        assert_eq!(text_source.read(), "new");
        assert_eq!(count_source.read(), 4);
        assert_eq!(target_source.read(), Some(ElementId::new(9)));
    }
}
