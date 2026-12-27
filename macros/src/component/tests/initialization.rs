use super::*;

#[test]
fn initialization_option_is_optional_order_independent_and_unique() {
    let plain: ComponentArgs = syn::parse_str("hierarchy: root").unwrap();
    assert!(plain.initialize.is_none());
    assert!(plain.prepare.is_none());
    assert!(plain.teardown_events.is_none());
    let cleanup: ComponentArgs =
        syn::parse_str("teardown_events: retire, hierarchy: root").unwrap();
    assert_eq!(cleanup.teardown_events.unwrap(), "retire");
    assert!(
        syn::parse_str::<ComponentArgs>("hierarchy: root, teardown_events: a, teardown_events: b")
            .is_err()
    );
    for source in [
        "prepare: refresh, hierarchy: root",
        "hierarchy: root, initialize: attach, prepare: refresh",
    ] {
        let args: ComponentArgs = syn::parse_str(source).unwrap();
        assert_eq!(args.prepare.unwrap(), "refresh");
    }
    for source in [
        "hierarchy: root, prepare: first, prepare: second",
        "hierarchy: root, prepare:",
        "prepare: refresh",
    ] {
        assert!(syn::parse_str::<ComponentArgs>(source).is_err());
    }
    for source in [
        "hierarchy: root, initialize: attach",
        "initialize: attach, hierarchy: root,",
    ] {
        let args: ComponentArgs = syn::parse_str(source).unwrap();
        assert_eq!(args.initialize.unwrap(), "attach");
    }
    for invalid in [
        "hierarchy: root, initialize: attach, initialize: other",
        "hierarchy: root, initialize:",
        "hierarchy: root, initialize: 42",
        "initialize: attach",
    ] {
        assert!(
            syn::parse_str::<ComponentArgs>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn preparation_is_fallible_and_runs_before_children_on_every_layout_visit() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test { #[child] root: Root, #[child] child: Child }
    };
    let args =
        syn::parse_str("hierarchy: root { child }, prepare: refresh, teardown_events: retire")
            .unwrap();
    let generated = impl_component(
        args,
        &input,
        &crate::get_var_names(),
        &crate::get_rust_paths(true),
    )
    .unwrap()
    .to_string();
    let method = generated_method(&generated, "fn before_compute_layout", "fn drop_widget");
    let call = quote::quote!(self.refresh(build_ctx)?;).to_string();
    assert_eq!(method.matches(&call).count(), 1);
    assert!(
        method.find(&call).unwrap() < method.find("self . root . before_compute_layout").unwrap()
    );
    let teardown = generated_method(&generated, "fn drop_events", "fn drop_animations");
    let call = quote::quote!(self.retire();).to_string();
    assert_eq!(teardown.matches(&call).count(), 1);
    assert!(teardown.find(&call).unwrap() < teardown.find(". drop_events").unwrap());
}

#[test]
fn initialization_runs_once_after_ownership_and_before_construction_commits() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child] root: Root,
            #[child] child: Child,
        }
    };
    let args = syn::parse_str("hierarchy: root { child }, initialize: attach").unwrap();
    let generated = impl_component(
        args,
        &input,
        &crate::get_var_names(),
        &crate::get_rust_paths(true),
    )
    .unwrap()
    .to_string();
    let build = generated_method(&generated, "fn build", "fn after_compute_layout");
    let call = quote::quote!(ret.attach(build_ctx)?;).to_string();
    assert_eq!(build.matches(&call).count(), 1);
    assert!(build.find("set_children").unwrap() < build.find(&call).unwrap());
    assert!(build.find(&call).unwrap() < build.find("Ok (ret)").unwrap());
}
