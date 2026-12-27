//! Retain a layer projection; unchanged default hosts neither scan children nor allocate.
use super::super::host::MountedChild;
use std::{cell::RefCell, rc::Rc};
#[derive(Default)]
pub(crate) struct LayerOrder {
    cache: RefCell<Option<Cached>>,
}
struct Cached {
    key: (u64, u64),
    indices: Option<Rc<[usize]>>,
}
impl LayerOrder {
    pub(crate) fn indices(
        &self,
        children: &[MountedChild],
        order_revision: u64,
    ) -> Option<Rc<[usize]>> {
        if children.len() < 2 {
            return None;
        }
        let key = (order_revision, crate::elements::paint_order::revision());
        if let Some(c) = self.cache.borrow().as_ref().filter(|c| c.key == key) {
            return c.indices.clone();
        }
        let ordered = children
            .windows(2)
            .all(|p| p[0].widget.paint_order() <= p[1].widget.paint_order());
        let indices = if ordered {
            None
        } else {
            let mut order: Vec<_> = (0..children.len()).collect();
            order.sort_unstable_by_key(|&i| (children[i].widget.paint_order(), i));
            Some(Rc::from(order))
        };
        *self.cache.borrow_mut() = Some(Cached {
            key,
            indices: indices.clone(),
        });
        indices
    }
}
