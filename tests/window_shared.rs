use gfx_ui::{build::Widget, elements::Rect, testing::with_build_context};
use std::{cell::Cell, rc::Rc};
#[test]
fn resources_are_initialized_once_per_window_scope_and_type() {
    with_build_context(|ctx| {
        let calls = Cell::new(0);
        let first = ctx.window_shared(|| {
            calls.set(calls.get() + 1);
            Cell::new(7u32)
        });
        let second = ctx.window_shared::<Cell<u32>>(|| panic!("duplicate initializer"));
        assert!(first.ptr_eq(&second));
        assert_eq!(calls.get(), 1);
        first.upgrade().unwrap().set(11);
        assert_eq!(second.upgrade().unwrap().get(), 11);
        let text = ctx.window_shared(|| String::from("independent type"));
        assert_eq!(&*text.upgrade().unwrap(), "independent type");
        let owner = Rect::build(ctx).unwrap();
        ctx.remove(owner.id()).unwrap();
        assert_eq!(first.upgrade().unwrap().get(), 11);
    });
}
#[test]
fn windows_with_equal_numeric_element_ids_never_share_resources() {
    with_build_context(|a| {
        let owner = Rect::build(a).unwrap();
        let first = a.window_shared(|| Cell::new(7u32));
        with_build_context(|b| {
            let other = Rect::build(b).unwrap();
            assert_eq!(owner.id(), other.id());
            let second = b.window_shared(|| Cell::new(13u32));
            assert!(!first.ptr_eq(&second));
            assert_eq!(second.upgrade().unwrap().get(), 13);
        });
        assert_eq!(first.upgrade().unwrap().get(), 7);
    });
}
#[test]
fn retained_weak_handles_do_not_retain_window_resources() {
    struct Resource(Rc<Cell<bool>>);
    impl Drop for Resource {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let released = Rc::new(Cell::new(false));
    let output = Rc::new(std::cell::RefCell::new(None));
    let retained = output.clone();
    let flag = released.clone();
    with_build_context(|ctx| {
        *output.borrow_mut() = Some(ctx.window_shared(|| Resource(flag)));
    });
    assert!(released.get());
    assert!(retained.borrow().as_ref().unwrap().upgrade().is_none());
}
#[test]
fn replacing_the_layout_tree_in_one_scene_has_an_independent_resource_scope() {
    with_build_context(|ctx| {
        let first = ctx.window_shared(|| Cell::new(7u32));
        let mut other = gfx_ui::layout::LayoutTree::new();
        std::mem::swap(ctx.tree, &mut other);
        let second = ctx.window_shared(|| Cell::new(13u32));
        assert!(!first.ptr_eq(&second));
        std::mem::swap(ctx.tree, &mut other);
        assert!(
            ctx.window_shared::<Cell<u32>>(|| panic!("old scope lost"))
                .ptr_eq(&first)
        );
    });
}
