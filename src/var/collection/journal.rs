use super::*;

impl<T> Journal<T> {
    pub(super) fn publish(&mut self, change: ListChange<T>) -> Vec<Rc<ListChange<T>>> {
        let revision = change.to;
        let change = Rc::new(change);
        let mut oldest = revision;
        self.observers.retain(|observer| {
            if let Some(observer) = observer.upgrade() {
                oldest = oldest.min(observer.get());
                true
            } else {
                false
            }
        });
        let mut retired = Vec::new();
        // Extract expired entries in one operation; callers drop their rows outside source borrows.
        while let Some(change) = self.history.pop_front_if(|change| change.to <= oldest) {
            retired.push(change);
        }
        self.history.push_back(change.clone());
        retired.push(std::mem::replace(&mut self.change, change));
        retired
    }
}
