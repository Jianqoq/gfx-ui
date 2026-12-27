use gfx_motion::{
    Inertia, InertiaOptions,
    gestures::{Constraints, Elastic},
    variants::Property,
};

/// Translation axes controlled by a native drag gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drag {
    #[default]
    None,
    X,
    Y,
    Both,
}
impl Drag {
    pub(super) fn axes(self) -> &'static [Property] {
        match self {
            Self::None => &[],
            Self::X => &[Property::X],
            Self::Y => &[Property::Y],
            Self::Both => &[Property::X, Property::Y],
        }
    }
    pub(super) fn contains(self, property: Property) -> bool {
        self.axes().contains(&property)
    }
}
/// A captured native modifier is evaluated once when an axis is released, never while probing
/// options or sampling frames. Equality identifies the authored callback, as for VariantResolver.
type TargetCallback = dyn Fn(Property, f64) -> Result<f64, gfx_motion::Error>;
#[derive(Clone)]
pub struct DragTargetModifier {
    callback: std::rc::Weak<TargetCallback>,
    _owner: Option<std::rc::Rc<TargetCallback>>,
}
impl DragTargetModifier {
    pub fn new(
        callback: impl Fn(Property, f64) -> Result<f64, gfx_motion::Error> + 'static,
    ) -> Self {
        let owner: std::rc::Rc<TargetCallback> = std::rc::Rc::new(callback);
        Self {
            callback: std::rc::Rc::downgrade(&owner),
            _owner: Some(owner),
        }
    }
    fn weak(&self) -> Self {
        Self {
            callback: self.callback.clone(),
            _owner: None,
        }
    }
    fn resolve(&self, property: Property, target: f64) -> Result<f64, gfx_motion::Error> {
        self.callback.upgrade().ok_or(gfx_motion::Error::Retired)?(property, target)
    }
}
impl PartialEq for DragTargetModifier {
    fn eq(&self, other: &Self) -> bool {
        self.callback.ptr_eq(&other.callback)
    }
}
impl std::fmt::Debug for DragTargetModifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DragTargetModifier(..)")
    }
}

/// Motion's drag-release defaults differ from its standalone inertia defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct DragTransition {
    pub modify_target: Option<DragTargetModifier>,
    pub power: f64,
    pub time_constant: f64,
    pub rest_delta: f64,
    pub rest_speed: Option<f64>,
    pub bounce_stiffness: Option<f64>,
    pub bounce_damping: Option<f64>,
}
impl Default for DragTransition {
    fn default() -> Self {
        Self {
            modify_target: None,
            power: 0.8,
            time_constant: 750.0,
            rest_delta: 1.0,
            rest_speed: Some(10.0),
            bounce_stiffness: None,
            bounce_damping: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Options {
    pub axes: Drag,
    pub listener: bool,
    pub momentum: bool,
    pub direction_lock: bool,
    pub propagation: bool,
    pub threshold: f64,
    pub elastic: [Elastic; 2],
    pub constraints: Constraints,
    pub snap: Drag,
    pub transition: DragTransition,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            axes: Drag::None,
            listener: true,
            momentum: true,
            direction_lock: false,
            propagation: false,
            threshold: 3.0,
            elastic: [Elastic::default(); 2],
            constraints: Constraints::default(),
            snap: Drag::None,
            transition: DragTransition::default(),
        }
    }
}
impl Options {
    pub(super) fn for_input(mut self) -> Self {
        // The descriptor owns captured resources. Retained input/session snapshots only borrow
        // them, so actual unmount releases callbacks even if a Rust widget value survives.
        self.transition.modify_target = self
            .transition
            .modify_target
            .as_ref()
            .map(DragTargetModifier::weak);
        self
    }
    pub(super) fn inertia(
        &self,
        property: Property,
        value: f64,
        velocity: f64,
        cancelled: bool,
    ) -> Result<Inertia, gfx_motion::Error> {
        let index = usize::from(property == Property::Y);
        let bounds = if index == 0 {
            self.constraints.x
        } else {
            self.constraints.y
        };
        let elastic = self.elastic[index];
        let soft = elastic.min != 0.0 || elastic.max != 0.0;
        let options = InertiaOptions {
            velocity: if self.momentum && !cancelled {
                velocity
            } else {
                0.0
            },
            power: self.transition.power,
            time_constant: self.transition.time_constant,
            rest_delta: self.transition.rest_delta,
            rest_speed: self.transition.rest_speed,
            bounce_stiffness: self.transition.bounce_stiffness.unwrap_or(if soft {
                200.0
            } else {
                1000000.0
            }),
            bounce_damping: self.transition.bounce_damping.unwrap_or(if soft {
                40.0
            } else {
                10000000.0
            }),
            min: if self.snap.contains(property) {
                Some(0.0)
            } else {
                bounds.min
            },
            max: if self.snap.contains(property) {
                Some(0.0)
            } else {
                bounds.max
            },
            modify_target: None,
        };
        if let Some(modifier) = self
            .transition
            .modify_target
            .as_ref()
            .filter(|_| !cancelled)
        {
            let target = modifier.resolve(property, value + options.power * options.velocity)?;
            Inertia::with_resolved_target(value, options, target)
        } else {
            Inertia::new(value, options)
        }
    }
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.threshold.is_finite() && self.threshold >= 0.0,
            "drag threshold must be finite and non-negative"
        );
        let mut probe = self.clone();
        probe.transition.modify_target = None;
        for (property, bounds, elastic) in [
            (Property::X, self.constraints.x, self.elastic[0]),
            (Property::Y, self.constraints.y, self.elastic[1]),
        ] {
            bounds.apply(0.0, elastic)?;
            probe.inertia(property, 0.0, 0.0, false)?;
        }
        Ok(())
    }
}
