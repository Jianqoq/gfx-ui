//! Validate ownership once; all code generation reads the resolved field metadata directly.
use super::*;
use crate::component::FieldAttribute;
use std::collections::HashSet;

impl ComponentArgs {
    pub(crate) fn resolve(
        self,
        fields: &HashMap<Ident, FieldInfo>,
    ) -> syn::Result<ComponentArgs<&FieldInfo>> {
        fn node<'info>(
            raw: Node,
            fields: &'info HashMap<Ident, FieldInfo>,
            seen: &mut HashSet<Ident>,
        ) -> syn::Result<Node<&'info FieldInfo>> {
            let field_info = fields.get(&raw.name).ok_or_else(|| {
                syn::Error::new_spanned(&raw.name, "component hierarchy field is not declared")
            })?;
            if !matches!(field_info.attribute, FieldAttribute::Child) {
                return Err(syn::Error::new_spanned(
                    &raw.name,
                    "component hierarchy requires a #[child] widget field",
                ));
            }
            if !seen.insert(raw.name.clone()) {
                return Err(syn::Error::new_spanned(
                    &raw.name,
                    "component hierarchy field appears more than once",
                ));
            }
            let children = raw
                .children
                .into_iter()
                .map(|child| node(child, fields, seen))
                .collect::<syn::Result<_>>()?;
            Ok(Node {
                name: raw.name,
                children,
                field_info,
            })
        }
        let mut seen = HashSet::new();
        let hierarchy = node(self.hierarchy, fields, &mut seen)?;
        for (name, field) in fields {
            if matches!(field.attribute, FieldAttribute::Child) && !seen.contains(name) {
                return Err(syn::Error::new_spanned(
                    name,
                    "child field must appear in the component hierarchy",
                ));
            }
        }
        Ok(ComponentArgs {
            hierarchy,
            initialize: self.initialize,
            prepare: self.prepare,
            after_prepare: self.after_prepare,
            teardown_events: self.teardown_events,
        })
    }
}

impl Node<&FieldInfo> {
    fn collect_field_infos<'info>(&'info self, fields: &mut Vec<&'info FieldInfo>) {
        fields.push(self.field_info);
        for child in &self.children {
            child.collect_field_infos(fields);
        }
    }
}

impl ComponentArgs<&FieldInfo> {
    pub(crate) fn all_component_fields(&self) -> Vec<&FieldInfo> {
        let mut fields = Vec::new();
        self.hierarchy.collect_field_infos(&mut fields);
        fields
    }
}
