//! Native subtree and window/body text declarations share one cached cascade.
use super::*;

impl BuildContext<'_> {
    /// Observe native text color at a live local owner. Prepare the returned reading in the
    /// consumer's preparation hook. This uses the same ancestor declarations as ordinary Text.
    pub fn text_color_reader(
        &mut self,
        owner: ElementId,
        scope: crate::text::TextColorScope,
    ) -> anyhow::Result<crate::text::TextColorReading> {
        crate::text::TextColorReading::new(self, owner, scope)
    }

    /// Observe sparse inherited text declarations before applying owner-local defaults.
    /// Call prepare on the returned reader in the consumer's preparation hook.
    pub fn text_style_reader(
        &mut self,
        owner: ElementId,
        scope: crate::text::TextStyleScope,
    ) -> anyhow::Result<crate::text::TextStyleReading> {
        crate::text::TextStyleReading::new(self, owner, scope)
    }

    /// Provide authored inheritable Text declarations at a native subtree owner. These overlay
    /// same-owner defaults per field. Explicit Text setters still override both declarations;
    /// local defaults/authored fields take priority over inherited ancestor fields.
    /// Values, state and owned derived sources are accepted; their lifetime ends at owner removal.
    /// Reactive sources update descendants without rebuilding children.
    /// Rebinding replaces the source, with one cleanup registration per owner.
    pub fn provide_text_style<'a>(
        &mut self,
        owner: ElementId,
        source: impl Into<crate::var::VarArg<'a, crate::text::TextStyle>>,
    ) -> anyhow::Result<()> {
        self.provide_text_style_layer(
            owner,
            source.into(),
            crate::text_sys::style::TextStyleLayer::Authored,
        )
    }

    /// Provide foundational theme text fields without replacing the owner's component recipe.
    /// Component defaults and authored fields take priority per field, in either registration order.
    pub fn provide_base_text_style<'a>(
        &mut self,
        owner: ElementId,
        source: impl Into<crate::var::VarArg<'a, crate::text::TextStyle>>,
    ) -> anyhow::Result<()> {
        self.provide_text_style_layer(
            owner,
            source.into(),
            crate::text_sys::style::TextStyleLayer::Base,
        )
    }

    /// Provide the owner's default Text recipe, independently of application-authored fields.
    /// Authored same-owner fields override these defaults; omitted fields retain the recipe.
    /// Rebinding replaces only this default source, irrespective of registration order.
    pub fn provide_default_text_style<'a>(
        &mut self,
        owner: ElementId,
        source: impl Into<crate::var::VarArg<'a, crate::text::TextStyle>>,
    ) -> anyhow::Result<()> {
        self.provide_text_style_layer(
            owner,
            source.into(),
            crate::text_sys::style::TextStyleLayer::Defaults,
        )
    }

    /// Reserve an independent text recipe for a component wrapper on a live native root.
    /// Retain the returned handle, then set its source after configuring the wrapped component.
    pub fn text_style_overlay(
        &mut self,
        owner: &impl Widget,
    ) -> anyhow::Result<crate::text::TextStyleOverlay> {
        self.validate_widget_owner(owner)?;
        self.text_style_overlay_at(owner.id())
    }

    /// Reserve an independent recipe on a live element discovered by querying this layout tree.
    /// Obtain the ID from the current context. Widget handles retained across contexts should
    /// use `text_style_overlay` for explicit widget ownership validation.
    pub fn text_style_overlay_at(
        &mut self,
        owner: ElementId,
    ) -> anyhow::Result<crate::text::TextStyleOverlay> {
        self.ensure_text_style_owner(owner)?;
        self.scene.text_styles.overlay(
            owner,
            self.tree.scope().clone(),
            Rc::downgrade(self.redraw_signal),
        )
    }

    fn provide_text_style_layer(
        &mut self,
        owner: ElementId,
        source: crate::var::VarArg<'_, crate::text::TextStyle>,
        layer: crate::text_sys::style::TextStyleLayer,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        let source = crate::text_sys::style::TextStyleSource::from(source);
        source.state.get_ref().validate()?;
        self.ensure_text_style_owner(owner)?;
        self.scene.text_styles.insert(owner, layer, source);
        self.redraw_signal.set(true);
        Ok(())
    }
}

impl BuildContext<'_> {
    /// Supply the window/body theme foundation, including physically separate text roots.
    /// Local declarations and window-authored fields override it per property.
    /// The window owns derived producers; replacing the layer or closing the window retires them.
    /// Register during window setup, never inside a dynamic child construction transaction.
    pub fn provide_window_base_text_style<'a>(
        &mut self,
        source: impl Into<crate::var::VarArg<'a, crate::text::TextStyle>>,
    ) -> anyhow::Result<()> {
        self.provide_window_text_style_layer(
            source.into(),
            crate::text_sys::style::TextStyleLayer::Base,
        )
    }

    /// Supply app-authored window/body text declarations beneath all local widget declarations.
    /// This is an explicit document-level scope, independent of which widget is the layout root.
    /// A local theme call must not implicitly change this scope.
    pub fn provide_window_text_style<'a>(
        &mut self,
        source: impl Into<crate::var::VarArg<'a, crate::text::TextStyle>>,
    ) -> anyhow::Result<()> {
        self.provide_window_text_style_layer(
            source.into(),
            crate::text_sys::style::TextStyleLayer::Authored,
        )
    }

    fn provide_window_text_style_layer(
        &mut self,
        source: crate::var::VarArg<'_, crate::text::TextStyle>,
        layer: crate::text_sys::style::TextStyleLayer,
    ) -> anyhow::Result<()> {
        self.tree.validate_window_resource_mutation()?;
        let source = crate::text_sys::style::TextStyleSource::from(source);
        source.state.get_ref().validate()?;
        self.scene.text_styles.insert_window(layer, source);
        self.redraw_signal.set(true);
        Ok(())
    }

    /// Choose this owner's inherited text ancestry without moving or rebuilding any widgets.
    /// Window roots retain their own declarations and inherit the explicit window/body scope,
    /// excluding logical widget ancestors. Ordinary native portals keep NativeAncestors unless
    /// the caller explicitly chooses Window. Readings, currentColor and Text share this policy.
    pub fn set_text_style_inheritance(
        &mut self,
        owner: &impl Widget,
        inheritance: crate::text::TextStyleInheritance,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self.scene.text_styles.inheritance(owner.id()) != inheritance {
            self.ensure_text_style_owner(owner.id())?;
            self.scene
                .text_styles
                .set_inheritance(owner.id(), inheritance);
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    fn ensure_text_style_owner(&mut self, owner: ElementId) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        if !self.scene.text_styles.contains(owner) {
            self.on_unmount(owner, move |ctx| {
                ctx.scene.text_styles.remove(owner);
                ctx.redraw_signal.set(true);
                Ok(())
            })?;
        }
        Ok(())
    }
}
