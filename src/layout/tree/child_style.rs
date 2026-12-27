//! Owner-scoped style declarations layered over live authored widget styles.
use super::*;
use taffy::{
    AlignSelf, Dimension, ExpandedDimension, ExpandedLengthPercentageAuto, LengthPercentageAuto,
    Size,
};

pub(super) trait Field: Sized {
    type Value: Copy + PartialEq;
    type Declaration;
    type Rule: Copy + PartialEq;
    fn rules(tree: &LayoutTree) -> &Rules<Self>;
    fn rules_mut(tree: &mut LayoutTree) -> &mut Rules<Self>;
    fn read(style: &taffy::Style) -> Self::Value;
    fn write(style: &mut taffy::Style, value: Self::Value);
    fn resolve(declaration: Self::Declaration) -> anyhow::Result<Self::Rule>;
    fn effective(
        authored: Self::Value,
        declarations: &[(ElementId, Self::Rule)],
        explicit: ExplicitLayout,
    ) -> Self::Value;
}

pub(super) struct Alignment;
impl Field for Alignment {
    type Value = Option<AlignSelf>;
    type Declaration = Self::Value;
    type Rule = Self::Value;

    fn rules(tree: &LayoutTree) -> &Rules<Self> {
        &tree.child_alignments
    }

    fn rules_mut(tree: &mut LayoutTree) -> &mut Rules<Self> {
        &mut tree.child_alignments
    }

    fn read(style: &taffy::Style) -> Self::Value {
        style.align_self
    }

    fn write(style: &mut taffy::Style, value: Self::Value) {
        style.align_self = value;
    }

    fn resolve(declaration: Self::Declaration) -> anyhow::Result<Self::Rule> {
        Ok(declaration)
    }

    fn effective(
        authored: Self::Value,
        declarations: &[(ElementId, Self::Rule)],
        _: ExplicitLayout,
    ) -> Self::Value {
        declarations.last().map_or(authored, |(_, rule)| *rule)
    }
}

pub(super) enum SizeDeclaration {
    Fixed([f32; 2]),
    Width(Dimension),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SizeRule {
    Fixed(Size<Dimension>),
    Width(Dimension),
}

pub(super) struct PreferredSize;
impl Field for PreferredSize {
    type Value = Size<Dimension>;
    type Declaration = SizeDeclaration;
    type Rule = SizeRule;

    fn rules(tree: &LayoutTree) -> &Rules<Self> {
        &tree.child_sizes
    }

    fn rules_mut(tree: &mut LayoutTree) -> &mut Rules<Self> {
        &mut tree.child_sizes
    }

    fn read(style: &taffy::Style) -> Self::Value {
        style.size
    }

    fn write(style: &mut taffy::Style, value: Self::Value) {
        style.size = value;
    }

    fn resolve(declaration: Self::Declaration) -> anyhow::Result<Self::Rule> {
        match declaration {
            SizeDeclaration::Fixed([width, height]) => {
                anyhow::ensure!(
                    valid_dimension(width) && valid_dimension(height),
                    "child preferred size must be finite and nonnegative"
                );
                Ok(SizeRule::Fixed(Size {
                    width: Dimension::length(width),
                    height: Dimension::length(height),
                }))
            }
            SizeDeclaration::Width(width) => {
                if let ExpandedDimension::Length(value)
                | ExpandedDimension::Percent(value)
                | ExpandedDimension::FitContentPx(value)
                | ExpandedDimension::FitContentPercent(value) = width.expand()
                {
                    anyhow::ensure!(
                        valid_dimension(value),
                        "child width must be finite and nonnegative"
                    );
                }
                Ok(SizeRule::Width(width))
            }
        }
    }

    fn effective(
        mut authored: Self::Value,
        declarations: &[(ElementId, Self::Rule)],
        explicit: ExplicitLayout,
    ) -> Self::Value {
        // Important size rules override both the explicit width and normal parent declarations.
        let mut use_normal_width = !explicit.width;
        for &(_, declaration) in declarations.iter().rev() {
            match declaration {
                SizeRule::Fixed(size) => return size,
                SizeRule::Width(width) if use_normal_width => {
                    authored.width = width;
                    use_normal_width = false;
                }
                SizeRule::Width(_) => {}
            }
        }
        authored
    }
}

fn valid_dimension(value: f32) -> bool {
    value.is_finite() && value >= 0.
}

pub(super) struct HorizontalMargins;
impl Field for HorizontalMargins {
    type Value = [LengthPercentageAuto; 2];
    type Declaration = [Option<LengthPercentageAuto>; 2];
    type Rule = Self::Declaration;

    fn rules(tree: &LayoutTree) -> &Rules<Self> {
        &tree.child_horizontal_margins
    }

    fn rules_mut(tree: &mut LayoutTree) -> &mut Rules<Self> {
        &mut tree.child_horizontal_margins
    }

    fn read(style: &taffy::Style) -> Self::Value {
        [style.margin.left, style.margin.right]
    }

    fn write(style: &mut taffy::Style, value: Self::Value) {
        [style.margin.left, style.margin.right] = value;
    }

    fn resolve(declaration: Self::Declaration) -> anyhow::Result<Self::Rule> {
        for side in declaration.into_iter().flatten() {
            if let ExpandedLengthPercentageAuto::Length(value)
            | ExpandedLengthPercentageAuto::Percent(value) = side.expand()
            {
                anyhow::ensure!(value.is_finite(), "child margin must be finite");
            }
        }
        Ok(declaration)
    }

    fn effective(
        authored: Self::Value,
        declarations: &[(ElementId, Self::Rule)],
        explicit: ExplicitLayout,
    ) -> Self::Value {
        std::array::from_fn(|side| {
            if explicit.horizontal_margins[side] {
                authored[side]
            } else {
                declarations
                    .iter()
                    .rev()
                    .find_map(|(_, rule)| rule[side])
                    .unwrap_or(authored[side])
            }
        })
    }
}

pub(super) struct Inflexible;

impl Field for Inflexible {
    type Value = (f32, f32, Dimension);
    type Declaration = ();
    type Rule = Self::Value;

    fn rules(tree: &LayoutTree) -> &Rules<Self> {
        &tree.inflexible_children
    }

    fn rules_mut(tree: &mut LayoutTree) -> &mut Rules<Self> {
        &mut tree.inflexible_children
    }

    fn read(style: &taffy::Style) -> Self::Value {
        (style.flex_grow, style.flex_shrink, style.flex_basis)
    }

    fn write(style: &mut taffy::Style, value: Self::Value) {
        (style.flex_grow, style.flex_shrink, style.flex_basis) = value;
    }

    fn resolve(_: Self::Declaration) -> anyhow::Result<Self::Rule> {
        Ok((0., 0., Dimension::auto()))
    }

    fn effective(
        authored: Self::Value,
        declarations: &[(ElementId, Self::Rule)],
        _: ExplicitLayout,
    ) -> Self::Value {
        declarations.last().map_or(authored, |(_, rule)| *rule)
    }
}

pub(super) struct Rules<F: Field> {
    owners: FxHashMap<ElementId, Vec<ElementId>>,
    targets: FxHashMap<ElementId, Entry<F>>,
    topology_dirty: bool,
}
impl<F: Field> Default for Rules<F> {
    fn default() -> Self {
        Self {
            owners: FxHashMap::default(),
            targets: FxHashMap::default(),
            topology_dirty: false,
        }
    }
}

struct Entry<F: Field> {
    authored: F::Value,
    declarations: Vec<(ElementId, F::Rule)>,
}

impl<F: Field> Entry<F> {
    fn effective(&self, explicit: ExplicitLayout) -> F::Value {
        F::effective(self.authored, &self.declarations, explicit)
    }
}

impl<F: Field> Rules<F> {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.owners.is_empty() && self.targets.is_empty()
    }

    pub(super) fn topology_changed(&mut self) {
        self.topology_dirty |= !self.targets.is_empty();
    }

    pub(super) fn project(
        &mut self,
        id: ElementId,
        style: &mut taffy::Style,
        explicit: ExplicitLayout,
    ) {
        if let Some(entry) = self.targets.get_mut(&id) {
            // Keep the newest declaration, including changes made while covered.
            entry.authored = F::read(style);
            F::write(style, entry.effective(explicit));
        }
    }

    pub(super) fn authored(&self, id: ElementId) -> Option<F::Value> {
        self.targets.get(&id).map(|entry| entry.authored)
    }

    fn restore_authored(&self, id: ElementId, style: &mut taffy::Style) {
        if let Some(authored) = self.authored(id) {
            F::write(style, authored);
        }
    }

    fn detach_owner_target(&mut self, owner: ElementId, target: ElementId) {
        if let Some(targets) = self.owners.get_mut(&owner) {
            targets.retain(|t| *t != target);
            if targets.is_empty() {
                self.owners.remove(&owner);
            }
        }
    }
}

impl LayoutTree {
    /// Replace one ancestor's descendant alignment declarations without rebinding widget properties.
    ///
    /// The last installed owner wins; updating an owner preserves its precedence. Clearing it
    /// reveals previous owners or the latest authored value. All targets are validated atomically.
    pub fn set_owned_child_alignments(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, Option<AlignSelf>)>,
    ) -> anyhow::Result<bool> {
        self.set_owned_child_style::<Alignment>(owner, declarations)
    }

    /// Set an ancestor's preferred sizes for specific descendants in logical pixels.
    ///
    /// Width and height are projected together. Authored dimensions, their reactive bindings,
    /// other style fields, and min/max/flex constraints remain active. The last installed
    /// owner wins; updates keep that owner's precedence. Passing an empty set restores any
    /// previous owner's rule or the latest authored dimensions. All inputs validate atomically.
    pub fn set_owned_child_sizes(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, [f32; 2])>,
    ) -> anyhow::Result<bool> {
        self.set_owned_child_style::<PreferredSize>(
            owner,
            declarations
                .into_iter()
                .map(|(id, size)| (id, SizeDeclaration::Fixed(size))),
        )
    }

    /// Set normal preferred widths for live descendants, replacing this owner's size declarations.
    ///
    /// Explicit widget widths and fixed owner sizes take precedence. Auto, percentages and
    /// intrinsic keywords are accepted. Height and the latest underlying width stay live.
    pub fn set_owned_child_widths(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, Dimension)>,
    ) -> anyhow::Result<bool> {
        self.set_owned_child_style::<PreferredSize>(
            owner,
            declarations
                .into_iter()
                .map(|(id, width)| (id, SizeDeclaration::Width(width))),
        )
    }

    /// Set normal physical left and right margin rules for specific live descendants.
    ///
    /// A missing side leaves prior rules and the authored margin available. Explicit widget
    /// margins, including zero and auto, take precedence on their respective sides. Replacing
    /// an owner's rule preserves its order and leaves vertical margins and other fields live.
    pub fn set_owned_child_horizontal_margins(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, [Option<LengthPercentageAuto>; 2])>,
    ) -> anyhow::Result<bool> {
        self.set_owned_child_style::<HorizontalMargins>(owner, declarations)
    }

    /// Apply a containing recipe's zero grow, zero shrink and automatic flex basis.
    /// Clearing the resolved target set reveals the latest authored flex declarations.
    pub fn set_owned_inflexible_children(
        &mut self,
        owner: ElementId,
        targets: impl IntoIterator<Item = ElementId>,
    ) -> anyhow::Result<bool> {
        self.set_owned_child_style::<Inflexible>(
            owner,
            targets.into_iter().map(|target| (target, ())),
        )
    }

    fn set_owned_child_style<F: Field>(
        &mut self,
        owner: ElementId,
        declarations: impl IntoIterator<Item = (ElementId, F::Declaration)>,
    ) -> anyhow::Result<bool> {
        self.ensure_candidate_node(owner)?;
        self.node(owner)?;
        let mut next = FxHashMap::default();
        for (target, value) in declarations {
            self.ensure_candidate_node(target)?;
            anyhow::ensure!(
                target != owner
                    && self
                        .node(target)?
                        .ancestors()
                        .skip(1)
                        .any(|a| a.id() == owner),
                "style target must be a live descendant of its owner"
            );
            anyhow::ensure!(
                next.insert(target, F::resolve(value)?).is_none(),
                "style target must not be declared twice"
            );
        }
        self.reconcile_child_style::<F>()?;
        let rules = F::rules(self);
        if rules.owners.get(&owner).map_or(next.is_empty(), |old| {
            old.len() == next.len()
                && old.iter().all(|id| {
                    rules.targets[id]
                        .declarations
                        .iter()
                        .any(|d| d.0 == owner && next.get(id) == Some(&d.1))
                })
        }) {
            return Ok(false);
        }
        let old = F::rules_mut(self).owners.remove(&owner).unwrap_or_default();
        let mut changed = false;
        for target in old {
            if !next.contains_key(&target) {
                changed |= self.remove_child_style_declaration::<F>(owner, target)?;
            }
        }
        let targets: Vec<_> = next.keys().copied().collect();
        for (target, value) in next {
            let authored = F::read(self.node(target)?.style());
            let explicit = self
                .explicit_layout
                .get(&target)
                .copied()
                .unwrap_or_default();
            let effective = {
                let entry = F::rules_mut(self)
                    .targets
                    .entry(target)
                    .or_insert_with(|| Entry {
                        authored,
                        declarations: Vec::new(),
                    });
                if let Some(existing) = entry.declarations.iter_mut().find(|d| d.0 == owner) {
                    existing.1 = value;
                } else {
                    entry.declarations.push((owner, value));
                }
                entry.effective(explicit)
            };
            changed |= self.set_effective_child_style::<F>(target, effective)?;
        }
        if !targets.is_empty() {
            F::rules_mut(self).owners.insert(owner, targets);
        }
        Ok(changed)
    }
    /// Clone the authored style for manual edits. `node().style()` reports committed/computed style.
    pub fn authored_taffy_style(&self, id: ElementId) -> anyhow::Result<taffy::Style> {
        let mut style = self.node(id)?.style().clone();
        self.child_alignments.restore_authored(id, &mut style);
        self.child_sizes.restore_authored(id, &mut style);
        self.child_horizontal_margins
            .restore_authored(id, &mut style);
        self.inflexible_children.restore_authored(id, &mut style);
        Ok(style)
    }
    fn set_effective_child_style<F: Field>(
        &mut self,
        target: ElementId,
        value: F::Value,
    ) -> anyhow::Result<bool> {
        let current = self.node(target)?.style();
        if F::read(current) == value {
            return Ok(false);
        }
        let mut style = current.clone();
        F::write(&mut style, value);
        self.tree.set_style(target.0, style)?;
        Ok(true)
    }
    fn remove_child_style_declaration<F: Field>(
        &mut self,
        owner: ElementId,
        target: ElementId,
    ) -> anyhow::Result<bool> {
        let explicit = self
            .explicit_layout
            .get(&target)
            .copied()
            .unwrap_or_default();
        let rules = F::rules_mut(self);
        let Some(entry) = rules.targets.get_mut(&target) else {
            return Ok(false);
        };
        entry.declarations.retain(|d| d.0 != owner);
        let effective = entry.effective(explicit);
        if entry.declarations.is_empty() {
            rules.targets.remove(&target);
        }
        self.set_effective_child_style::<F>(target, effective)
    }
    pub(super) fn remove_child_styles_for_node(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.remove_child_style_node::<Alignment>(id)?;
        self.remove_child_style_node::<PreferredSize>(id)?;
        self.remove_child_style_node::<HorizontalMargins>(id)?;
        self.remove_child_style_node::<Inflexible>(id)
    }

    fn remove_child_style_node<F: Field>(&mut self, id: ElementId) -> anyhow::Result<()> {
        if let Some(targets) = F::rules_mut(self).owners.remove(&id) {
            for target in targets {
                self.remove_child_style_declaration::<F>(id, target)?;
            }
        }
        let rules = F::rules_mut(self);
        if let Some(entry) = rules.targets.remove(&id) {
            for (owner, _) in entry.declarations {
                rules.detach_owner_target(owner, id);
            }
        }
        Ok(())
    }

    pub(super) fn reconcile_child_styles(&mut self) -> anyhow::Result<()> {
        self.reconcile_child_style::<Alignment>()?;
        self.reconcile_child_style::<PreferredSize>()?;
        self.reconcile_child_style::<HorizontalMargins>()?;
        self.reconcile_child_style::<Inflexible>()
    }

    fn reconcile_child_style<F: Field>(&mut self) -> anyhow::Result<()> {
        if !std::mem::take(&mut F::rules_mut(self).topology_dirty) {
            return Ok(());
        }
        let mut invalid = Vec::new();
        let mut deferred = false;
        for (&target, entry) in &F::rules(self).targets {
            // Candidate measurement cannot publish pending changes to committed siblings.
            if self
                .candidate
                .as_ref()
                .is_some_and(|c| !c.owned.contains(&target))
            {
                deferred = true;
                continue;
            }
            for &(owner, _) in &entry.declarations {
                let valid = self
                    .node(target)
                    .is_ok_and(|n| n.ancestors().skip(1).any(|a| a.id() == owner));
                if !valid {
                    invalid.push((owner, target));
                }
            }
        }
        F::rules_mut(self).topology_dirty = deferred;
        for (owner, target) in invalid {
            self.remove_child_style_declaration::<F>(owner, target)?;
            F::rules_mut(self).detach_owner_target(owner, target);
        }
        Ok(())
    }
}
