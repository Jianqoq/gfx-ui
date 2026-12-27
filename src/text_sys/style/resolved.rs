//! Read sparse declarations instead of installing component-local inheritance cascades.
use super::{TextStyle, TextStyleScope, reading::Reading};
use crate::{build::BuildContext, ids::ElementId, var::State};

/// Live inherited text declarations at a native owner, resolved independently for each field.
/// Unspecified fields remain None; this does not insert Text's leaf defaults or mutate descendants.
/// Call prepare in the consumer's preparation hook before reading the source. Stable preparation
/// reuses ancestry and subscriptions. Removal, window teardown and handle drop retire observation.
pub struct TextStyleReading(pub(super) Reading<TextStyle>);
impl TextStyleReading {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        owner: ElementId,
        scope: TextStyleScope,
    ) -> anyhow::Result<Self> {
        Ok(Self(Reading::new(ctx, owner, scope.into(), resolve)?))
    }
    pub fn source(&self) -> State<TextStyle> {
        self.0.source()
    }
    pub fn is_alive(&self) -> bool {
        self.0.is_alive()
    }
    pub fn prepare(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        self.0.prepare(ctx)
    }
}
fn resolve(sources: &[State<TextStyle>]) -> anyhow::Result<TextStyle> {
    let mut value = TextStyle::default();
    for source in sources.iter().rev() {
        value.overlay(&source.get_ref());
    }
    value.validate()?;
    Ok(value)
}
