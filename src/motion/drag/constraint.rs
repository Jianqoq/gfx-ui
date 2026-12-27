use super::DragState;
use crate::{
    build::{BuildContext, Widget},
    layout::LayoutTreeScope,
    motion::{MotionController, controller::Node},
    var::{StateCell, Subscription},
};
use gfx_motion::{
    gestures::Constraints,
    layout::{Axis, Box2},
};
use peniko::kurbo::{Affine, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

pub(in crate::motion) struct Geometry {
    pub bounds: StateCell<Option<Rect>>,
    pub followers: Cell<usize>,
}
/// A window-scoped, weak reference to the constraint element's actual native geometry.
#[derive(Clone)]
pub struct DragConstraintRef(Weak<RefCell<Node>>);
impl PartialEq for DragConstraintRef {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for DragConstraintRef {}
impl std::fmt::Debug for DragConstraintRef {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_tuple("DragConstraintRef")
            .field(&self.0.as_ptr())
            .finish()
    }
}
impl MotionController {
    pub fn drag_constraint_ref(&self) -> DragConstraintRef {
        let mut node = self.0.borrow_mut();
        if node.geometry.is_none() {
            node.geometry = Some(Rc::new(Geometry {
                bounds: StateCell::new(node.last_bounds),
                followers: Cell::new(0),
            }));
        }
        DragConstraintRef(Rc::downgrade(&self.0))
    }
}
impl DragConstraintRef {
    pub(in crate::motion) fn validate(
        &self,
        ctx: &BuildContext<'_>,
        owner: &MotionController,
    ) -> anyhow::Result<()> {
        let node = self
            .0
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("drag constraint was removed"))?;
        node.borrow().validate(ctx)?;
        anyhow::ensure!(
            !Rc::ptr_eq(&node, &owner.0),
            "a drag constraint must be a separate native element"
        );
        Ok(())
    }
    fn geometry(&self, scope: &LayoutTreeScope) -> Option<Rc<Geometry>> {
        let node = self.0.upgrade()?;
        let node = node.borrow();
        if !node.is_live_in(scope) {
            return None;
        }
        node.geometry.clone()
    }
}
pub(super) struct Reference {
    pub target: DragConstraintRef,
    source: Rc<Geometry>,
    _subscription: Subscription,
}
impl Drop for Reference {
    fn drop(&mut self) {
        self.source.followers.set(self.source.followers.get() - 1);
    }
}
impl DragState {
    pub(in crate::motion) fn reference<W: Widget>(
        &mut self,
        view: &W,
        target: Option<DragConstraintRef>,
    ) {
        let scope = {
            let raw = self.raw.borrow();
            if raw.reference.as_ref().map(|reference| &reference.target) == target.as_ref() {
                return;
            }
            raw.scope.clone()
        };
        let reference = target.and_then(|target| {
            let source = target.geometry(&scope)?;
            let subscription = view
                .get_base()
                .motion_subscription(view.id(), &source.bounds);
            source.followers.set(
                source
                    .followers
                    .get()
                    .checked_add(1)
                    .expect("motion geometry follower count exhausted"),
            );
            Some(Reference {
                _subscription: subscription,
                source,
                target,
            })
        });
        let retired = {
            let mut raw = self.raw.borrow_mut();
            let point = raw.last;
            raw.end(point, true);
            raw.reference_ready = reference.is_none();
            raw.options.constraints = self.config.constraints;
            std::mem::replace(&mut raw.reference, reference)
        };
        drop(retired);
    }
    fn measured_constraints(
        &self,
        inverse: Affine,
        width: f64,
        height: f64,
    ) -> anyhow::Result<Option<Constraints>> {
        let (target, scope) = {
            let raw = self.raw.borrow();
            let Some(reference) = &raw.reference else {
                return Ok(Some(self.config.constraints));
            };
            (reference.target.clone(), raw.scope.clone())
        };
        let Some(geometry) = target.geometry(&scope) else {
            return Ok(None);
        };
        let Some(bounds) = geometry.bounds.get_val() else {
            return Ok(None);
        };
        let bounds = inverse.transform_rect_bbox(bounds);
        Ok(Some(Constraints::from_viewport(
            Box2 {
                x: Axis {
                    min: 0.0,
                    max: width,
                },
                y: Axis {
                    min: 0.0,
                    max: height,
                },
            },
            Box2 {
                x: Axis {
                    min: bounds.x0,
                    max: bounds.x1,
                },
                y: Axis {
                    min: bounds.y0,
                    max: bounds.y1,
                },
            },
        )?))
    }
    pub(in crate::motion) fn configure_reference_bounds(
        &mut self,
        basis: Affine,
        width: f64,
        height: f64,
    ) -> anyhow::Result<()> {
        let inverse = crate::utils::transform::try_inverse(basis)
            .ok_or_else(|| anyhow::anyhow!("invalid drag constraint transform"))?;
        let measured = self.measured_constraints(inverse, width, height)?;
        let mut raw = self.raw.borrow_mut();
        raw.reference_ready = measured.is_some();
        if let Some(measured) = measured {
            if raw.options.constraints != measured {
                raw.options.constraints = measured;
                if let Some(session) = &mut self.session {
                    session.options.constraints = measured;
                }
                if raw.tracking {
                    let (point, time) = (raw.last, raw.time());
                    raw.push(super::Input::Move { point, time });
                }
            }
        } else {
            let point = raw.last;
            raw.end(point, true);
        }
        Ok(())
    }
}
