use super::*;
use crate::{
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    motion::binding::Binding,
};
use std::{cell::RefCell, time::Duration};

fn install_finite_unmount_chain(
    ctx: &mut BuildContext<'_>,
    remaining: usize,
    visits: Rc<Cell<usize>>,
) -> crate::errors::Result<()> {
    let owner = Rect::build(ctx)?;
    ctx.event_hooks.on_unmount(
        owner.id(),
        Box::new(move |ctx| {
            visits.set(visits.get() + 1);
            if remaining != 0 {
                install_finite_unmount_chain(ctx, remaining - 1, visits.clone())?;
            }
            Ok(())
        }),
    );
    Ok(())
}

#[test]
fn cleanup_finishes_all_finite_unmount_allocations_without_a_generation_limit() {
    for candidate in [false, true] {
        for generations in [0, 1, 128] {
            crate::testing::with_build_context(|ctx| {
                let baseline = ctx.tree.node_count();
                let visits = Rc::new(Cell::new(0));
                if candidate {
                    let transaction = ctx.begin_candidate_transaction().unwrap();
                    install_finite_unmount_chain(ctx, generations, visits.clone()).unwrap();
                    ctx.rollback_candidate_transaction(transaction).unwrap();
                } else {
                    assert!(
                        ctx.construct::<()>(|ctx| {
                            install_finite_unmount_chain(ctx, generations, visits.clone())?;
                            Err(anyhow::anyhow!("reject candidate ownership").into())
                        })
                        .is_err()
                    );
                }
                assert_eq!(
                    visits.get(),
                    generations + 1,
                    "candidate={candidate}, generations={generations}"
                );
                assert_eq!(ctx.tree.node_count(), baseline);
                assert!(ctx.event_hooks.on_unmount.is_empty());
            });
        }
    }
}

#[test]
fn failed_construction_releases_nodes_callbacks_commands_animations_and_text_buffers() {
    crate::testing::with_build_context(|ctx| {
        let committed = Rect::build(ctx).unwrap();
        let baseline = ctx.tree.node_count();
        let buffer = RefCell::new(None);
        let callback = RefCell::new(None);
        let command = RefCell::new(None);
        let animation = RefCell::new(None);
        let id = Cell::new(None);
        let result = ctx.construct::<()>(|ctx| {
            let mut text = Text::build(ctx)?;
            text.before_compute_layout(ctx, true)?;
            assert!(Rc::strong_count(&text.buffer) > 1);
            *buffer.borrow_mut() = Some(Rc::downgrade(&text.buffer));
            let owner = text.id();
            id.set(Some(owner));
            let held = Rc::new(());
            *callback.borrow_mut() = Some(Rc::downgrade(&held));
            text.on_hovered(ctx, move |_| {
                let _ = &held;
                Ok(())
            });
            let held = Rc::new(());
            *command.borrow_mut() = Some(Rc::downgrade(&held));
            ctx.register_command(
                owner,
                &Command::new("construction.command", "Owned", move |_| {
                    let _ = &held;
                    Ok(())
                }),
            )?;
            let held = Rc::new(());
            *animation.borrow_mut() = Some(Rc::downgrade(&held));
            let mut pending = Binding::new(owner, Duration::from_secs(1));
            pending.on_complete = Some(Box::new(move || {
                let _ = &held;
            }));
            ctx.motion_manager.insert_animation(pending);
            Err(anyhow::anyhow!("construction rejected after registration").into())
        });
        assert!(result.is_err());
        assert_eq!(ctx.tree.node_count(), baseline);
        assert!(ctx.tree.has_node(committed.id()));
        assert!(!ctx.event_hooks.on_hovered.contains_key(&id.get().unwrap()));
        assert!(
            !ctx.motion_manager
                .has_component_animation(&id.get().unwrap())
        );
        assert!(buffer.borrow().as_ref().unwrap().upgrade().is_none());
        for weak in [&callback, &command, &animation] {
            assert!(weak.borrow().as_ref().unwrap().upgrade().is_none());
        }
        let retry = ctx.construct(|ctx| Text::build(ctx)).unwrap();
        assert_eq!(ctx.tree.node_count(), baseline + 1);
        assert!(ctx.tree.has_node(retry.id()));
    });
}

#[test]
fn nested_success_is_owned_by_outer_construction_and_nested_failure_is_local() {
    crate::testing::with_build_context(|ctx| {
        let baseline = ctx.tree.node_count();
        let result = ctx.construct::<()>(|ctx| {
            let parent = Rect::build(ctx)?;
            let child = ctx.construct(|ctx| Rect::build(ctx))?;
            ctx.add_child(parent.id(), child.id())?;
            assert!(
                ctx.construct::<()>(|ctx| {
                    let _ = Text::build(ctx)?;
                    Err(anyhow::anyhow!("inner failure").into())
                })
                .is_err()
            );
            assert!(ctx.tree.has_node(parent.id()));
            assert!(ctx.tree.has_node(child.id()));
            Err(anyhow::anyhow!("outer failure").into())
        });
        assert!(result.is_err());
        assert_eq!(ctx.tree.node_count(), baseline);
    });
}

#[test]
fn construction_inside_candidate_does_not_open_another_candidate_transaction() {
    crate::testing::with_build_context(|ctx| {
        let committed = Rect::build(ctx).unwrap();
        let transaction = ctx.begin_candidate_transaction().unwrap();
        let root = ctx
            .construct(|ctx| {
                let root = Rect::build(ctx)?;
                assert!(
                    ctx.construct::<()>(|ctx| {
                        let _ = Text::build(ctx)?;
                        Err(anyhow::anyhow!("failed inner candidate construction").into())
                    })
                    .is_err()
                );
                Ok(root)
            })
            .unwrap();
        assert_eq!(ctx.tree.node_count(), 2);
        ctx.commit_candidate_children(transaction, committed.id(), &[], &[root.id()])
            .unwrap();
        assert_eq!(ctx.tree.children(committed.id()).unwrap(), [root.id()]);
    });
}

#[test]
fn construction_and_unmount_panics_do_not_skip_later_cleanup_or_poison_future_scopes() {
    crate::testing::with_build_context(|ctx| {
        let baseline = ctx.tree.node_count();
        let later = Rc::new(Cell::new(false));
        let result = ctx.construct::<()>(|ctx| {
            let root = Rect::build(ctx)?;
            ctx.event_hooks
                .on_unmount(root.id(), Box::new(|_| panic!("first cleanup panicked")));
            let later = later.clone();
            ctx.event_hooks.on_unmount(
                root.id(),
                Box::new(move |_| {
                    later.set(true);
                    anyhow::bail!("second cleanup failed")
                }),
            );
            panic!("constructor panicked");
        });
        let error = result.unwrap_err();
        let errors = match &error {
            crate::errors::AppError::Other(error) => {
                error.downcast_ref::<TeardownErrors>().unwrap().errors()
            }
            _ => panic!("expected aggregate"),
        };
        assert_eq!(errors.len(), 3);
        assert!(later.get());
        assert_eq!(ctx.tree.node_count(), baseline);
        let retry = ctx.construct(|ctx| Rect::build(ctx)).unwrap();
        assert!(ctx.tree.has_node(retry.id()));
    });
}

#[derive(crate::macros::WidgetTrace)]
struct FailedChild {
    #[widget_trace]
    root: Box<Rect>,
}
impl Widget for FailedChild {
    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }
    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        let _ = Text::build(ctx)?;
        Err(anyhow::anyhow!("later component child failed").into())
    }
    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        visible: bool,
    ) -> crate::errors::Result<bool> {
        self.root.before_compute_layout(ctx, visible)
    }
    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.root.after_compute_layout(ctx)
    }
    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.root.render(ctx)
    }
    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.root.drop_widget(ctx)
    }
    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.root.drop_events(ctx)
    }
    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.root.drop_animations(ctx)
    }
    fn contains_point(&self, point: (f32, f32)) -> crate::errors::Result<bool> {
        self.root.contains_point(point)
    }
    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        point: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.root.hit_test(result, point, clip)
    }
}

impl StyleExt for FailedChild {
    fn style_mut(&mut self) -> &mut crate::layout::Style {
        self.root.style_mut()
    }
    fn style(&self) -> &crate::layout::Style {
        self.root.style()
    }
}

#[component(hierarchy: root { failed })]
struct FailedComponent {
    #[child]
    root: Rect,
    #[child]
    failed: FailedChild,
}

#[test]
fn generated_compound_build_retires_earlier_and_failed_child_allocations() {
    crate::testing::with_build_context(|ctx| {
        let baseline = ctx.tree.node_count();
        assert!(FailedComponent::build(ctx).is_err());
        assert_eq!(ctx.tree.node_count(), baseline);
    });
}

#[test]
fn cleanup_uses_child_before_parent_topology_even_when_parent_was_allocated_last() {
    crate::testing::with_build_context(|ctx| {
        let visited = Rc::new(RefCell::new(Vec::new()));
        let result = ctx.construct::<()>(|ctx| {
            let first = Rect::build(ctx)?;
            let second = Rect::build(ctx)?;
            let parent = Rect::build(ctx)?;
            ctx.add_child(parent.id(), first.id())?;
            ctx.add_child(parent.id(), second.id())?;
            for (id, index) in [(first.id(), 1), (second.id(), 2), (parent.id(), 3)] {
                let visited = visited.clone();
                ctx.event_hooks.on_unmount(
                    id,
                    Box::new(move |_| {
                        visited.borrow_mut().push(index);
                        Ok(())
                    }),
                );
            }
            Err(anyhow::anyhow!("construction failed").into())
        });
        assert!(result.is_err());
        assert_eq!(*visited.borrow(), [1, 2, 3]);
    });
}
