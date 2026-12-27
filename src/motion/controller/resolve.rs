//! Named/function target resolution is separate from native track lifetime and commits.
use super::{
    AnimationType, MotionController, MotionProps, Property, VariantContext, VariantInputs, Visual,
    resolve_variants_with, validate_visual,
};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
impl MotionController {
    pub(super) fn blocks_initial(props: &MotionProps, inherited: &VariantContext) -> bool {
        props.initial_target
            || props.initial.is_none() && props.initial_labels.is_none() && inherited.block_initial
    }
    pub(super) fn initial(
        props: &MotionProps,
        inherited: &VariantContext,
        inputs: VariantInputs<'_>,
    ) -> anyhow::Result<Visual> {
        if let Some(initial) = &props.initial {
            return Ok(initial.clone());
        }
        if let Some(labels) = &props.initial_labels {
            return Ok(resolve_variants_with(
                &props.variants,
                &props.dynamic,
                labels,
                inputs,
            )?);
        }
        if Self::blocks_initial(props, inherited) {
            return Self::layer(props, inherited, AnimationType::Animate, inputs);
        }
        if let Some(labels) = &inherited.initial {
            return Ok(resolve_variants_with(
                &props.variants,
                &props.dynamic,
                labels,
                inputs,
            )?);
        }
        // Omitted initial preserves the native base. Only initial=false selects animate at mount.
        // The previous fallback erased every mount transition, including size and opacity.
        Ok(Visual::default())
    }

    pub(super) fn layer(
        props: &MotionProps,
        inherited: &VariantContext,
        kind: AnimationType,
        inputs: VariantInputs<'_>,
    ) -> anyhow::Result<Visual> {
        // An explicit child prop replaces this inherited definition, not just its keys.
        // Per-property merging belongs between animation priorities and within label arrays.
        if kind == AnimationType::Animate && props.animate_explicit {
            return Ok(props.animate.clone());
        }
        if let Some(explicit) = props.layers.get(&kind) {
            return Ok(explicit.clone());
        }
        let labels = props
            .labels
            .get(&kind)
            .or_else(|| inherited.labels.get(&kind));
        let resolved = labels
            .map(|labels| resolve_variants_with(&props.variants, &props.dynamic, labels, inputs))
            .transpose()?
            .unwrap_or_default();
        validate_visual(&resolved)?;
        Ok(resolved)
    }
    pub(super) fn resolve_layers(
        props: &MotionProps,
        inherited: &VariantContext,
        active: &BTreeSet<AnimationType>,
        inputs: VariantInputs<'_>,
        suspended: &BTreeMap<AnimationType, Visual>,
    ) -> anyhow::Result<BTreeMap<AnimationType, Visual>> {
        let resolve = |kind| {
            suspended
                .get(&kind)
                .cloned()
                .map_or_else(|| Self::layer(props, inherited, kind, inputs), Ok)
        };
        let mut layers =
            BTreeMap::from([(AnimationType::Animate, resolve(AnimationType::Animate)?)]);
        for kind in active
            .union(&inherited.active)
            .filter(|kind| **kind != AnimationType::Animate)
        {
            layers.insert(*kind, resolve(*kind)?);
        }
        Ok(layers)
    }
    pub(super) fn merge_layers(
        layers: &BTreeMap<AnimationType, Visual>,
    ) -> (Visual, BTreeSet<Property>, BTreeSet<Property>) {
        let mut target = Visual::default();
        for layer in layers.values() {
            target.0.extend(&layer.0);
        }
        let keys = |kind| {
            layers
                .get(&kind)
                .map(|layer| layer.0.keys().copied().collect())
                .unwrap_or_default()
        };
        (
            target,
            keys(AnimationType::Exit),
            keys(AnimationType::Animate),
        )
    }
}
