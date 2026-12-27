use super::*;

mod initialization;

#[test]
fn hierarchy_resolution_rejects_unknown_default_duplicate_and_unowned_child_fields() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child] root: Root,
            #[child] child: Child,
            #[default(false)] flag: bool,
        }
    };
    for (hierarchy, message) in [
        ("missing { child }", "field is not declared"),
        ("root { missing child }", "field is not declared"),
        ("root { flag child }", "requires a #[child] widget field"),
        ("root { child child }", "field appears more than once"),
        ("root", "child field must appear in the component hierarchy"),
    ] {
        let args = syn::parse_str(&format!("hierarchy: {hierarchy}")).unwrap();
        let error = impl_component(
            args,
            &input,
            &crate::get_var_names(),
            &crate::get_rust_paths(true),
        )
        .unwrap_err();
        assert!(error.to_string().contains(message), "{hierarchy}: {error}");
    }
}

fn fields(input: &DeriveInput) -> HashMap<Ident, FieldInfo> {
    parse_named_fields(&get_named_fields(input).unwrap()).unwrap()
}

fn generated_method<'a>(generated: &'a str, start: &str, next: &str) -> &'a str {
    let method = &generated[generated.find(start).expect("generated method")..];
    &method[..method.find(next).expect("following generated method")]
}

fn portal_chain_codegen(depth: usize) -> (String, String) {
    assert!(depth >= 2);
    let field_source = (0..depth)
        .map(|index| {
            let portal = if index + 1 == depth { "#[portal]" } else { "" };
            format!("#[child] {portal} node{index}: Node{index},")
        })
        .collect::<String>();
    let input: DeriveInput = syn::parse_str(&format!("struct Test {{ {field_source} }}")).unwrap();
    let mut hierarchy = format!("node{}", depth - 1);
    for index in (0..depth - 1).rev() {
        hierarchy = format!("node{index} {{ {hierarchy} }}");
    }
    let args: ComponentArgs = syn::parse_str(&format!("hierarchy: {hierarchy}")).unwrap();
    let field_infos = fields(&input);
    let args = args.resolve(&field_infos).unwrap();
    let rust_paths = crate::get_rust_paths(true);
    let var_names = crate::get_var_names();
    (
        args.render_portals(&var_names, &rust_paths).to_string(),
        args.hit_test_portals(&rust_paths).to_string(),
    )
}

#[test]
fn portal_z_index_is_parsed_without_changing_static_child_ownership() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            #[portal(7)]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { panel }").unwrap();
    let fields = fields(&input);
    let panel: Ident = syn::parse_quote!(panel);

    validate_portals(&args, &fields).unwrap();
    assert_eq!(fields[&panel].portal_z_index(), Some(7));
    assert_eq!(fields[&panel].attribute, FieldAttribute::Child);
}

#[test]
fn component_root_cannot_be_lifted_out_of_itself() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            #[portal]
            root: Root,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root").unwrap();
    let error = validate_portals(&args, &fields(&input)).unwrap_err();
    assert!(error.to_string().contains("root cannot be a portal"));
}

#[test]
fn portal_and_local_overlay_are_mutually_exclusive() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            #[overlay]
            #[portal]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { panel }").unwrap();
    let error = validate_portals(&args, &fields(&input)).unwrap_err();
    assert!(error.to_string().contains("cannot be combined"));
}

#[test]
fn portal_must_be_part_of_the_declared_hierarchy() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            #[portal]
            detached: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root").unwrap();
    let error = validate_portals(&args, &fields(&input)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("must appear in the component hierarchy")
    );
}

#[test]
fn portal_cannot_be_declared_twice_on_one_field() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            #[portal]
            #[portal(1)]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { panel }").unwrap();
    let error = validate_portals(&args, &fields(&input)).unwrap_err();
    assert!(error.to_string().contains("only one #[portal]"));
}

#[test]
fn portal_requires_a_widget_child_field() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[default(Panel::new())]
            #[portal]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { panel }").unwrap();
    let error = validate_portals(&args, &fields(&input)).unwrap_err();
    assert!(error.to_string().contains("requires a #[child]"));
}

// Regression: generated teardown used `?` after every child. The first failure skipped all later
// siblings and the root, leaving framework resources mounted. Every generated phase must record
// each postorder result before returning the aggregate.
#[test]
fn teardown_codegen_is_failure_total_and_postorder() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            first: First,
            #[child]
            second: Second,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { first second }").unwrap();
    let generated = impl_component(
        args,
        &input,
        &crate::get_var_names(),
        &crate::get_rust_paths(true),
    )
    .unwrap()
    .to_string();

    for (method, next, call) in [
        ("fn drop_widget", "fn drop_events", "drop_widget"),
        ("fn drop_events", "fn drop_animations", "drop_events"),
        ("fn drop_animations", "}", "drop_animations"),
    ] {
        let body = generated_method(&generated, method, next);
        let first = body
            .find(&format!("self . first . as_mut () . {call}"))
            .unwrap();
        let second = body
            .find(&format!("self . second . as_mut () . {call}"))
            .unwrap();
        let root = body
            .find(&format!("self . root . as_mut () . {call}"))
            .unwrap();
        assert!(
            first < second && second < root,
            "teardown lost postorder: {body}"
        );
        assert_eq!(body.matches("__gfx_ui_teardown_errors . record").count(), 3);
        assert!(body.contains("__gfx_ui_teardown_errors . finish ()"));
    }
}

// Regression: the ordinary portal pass defers a dragged subtree. Its preview pass must therefore
// replay portal descendants as well as normal descendants or the portal disappears while dragging.
#[test]
fn drag_preview_codegen_replays_portals_in_the_frontmost_pass() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            #[portal]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { panel }").unwrap();
    let generated = impl_component(
        args,
        &input,
        &crate::get_var_names(),
        &crate::get_rust_paths(true),
    )
    .unwrap()
    .to_string();

    assert!(
        generated.matches("self . panel . render_portals").count() >= 2,
        "portal traversal was not generated for both ordinary and drag-preview passes"
    );
}

// Regression: a root with one portal used to generate unconditional portal calls for every field
// in the declared hierarchy. That made a single dynamic portal force a second walk through all
// portal-free siblings on every render and hit test.
#[test]
fn portal_codegen_guards_portal_free_sibling_types() {
    let input: DeriveInput = syn::parse_quote! {
        struct Test {
            #[child]
            root: Root,
            #[child]
            cold_branch: ColdBranch,
            #[child]
            #[portal]
            panel: Panel,
        }
    };
    let args: ComponentArgs = syn::parse_str("hierarchy: root { cold_branch panel }").unwrap();
    let generated = impl_component(
        args,
        &input,
        &crate::get_var_names(),
        &crate::get_rust_paths(true),
    )
    .unwrap()
    .to_string();

    let guard = "< ColdBranch as crate :: build :: Widget > :: HAS_PORTALS";
    assert!(
        generated_method(&generated, "fn hit_test_portals", "fn build").contains(guard),
        "portal hit testing must guard the portal-free sibling capability: {generated}"
    );
    assert!(
        generated_method(&generated, "fn render_portals", "fn before_compute_layout")
            .contains(guard),
        "portal rendering must guard the portal-free sibling capability: {generated}"
    );
    assert!(
        generated.contains("build_ctx . register_portal_owner (ret . id ())"),
        "a generated direct portal owner must join the runtime root registry only after build"
    );
}

#[test]
fn portal_capability_codegen_grows_linearly_with_hierarchy_depth() {
    let (render_10, hit_10) = portal_chain_codegen(10);
    let (render_20, hit_20) = portal_chain_codegen(20);
    let (render_40, hit_40) = portal_chain_codegen(40);

    for (depth, render, hit) in [
        (10, &render_10, &hit_10),
        (20, &render_20, &hit_20),
        (40, &render_40, &hit_40),
    ] {
        assert_eq!(
            render.matches("let __gfx_ui_portal_capability_").count(),
            depth
        );
        assert_eq!(
            hit.matches("let __gfx_ui_portal_capability_").count(),
            depth
        );
    }

    let size_10 = render_10.len() + hit_10.len();
    let size_20 = render_20.len() + hit_20.len();
    let size_40 = render_40.len() + hit_40.len();
    assert!(size_20 < size_10 * 3, "10={size_10}, 20={size_20}");
    assert!(size_40 < size_20 * 3, "20={size_20}, 40={size_40}");
}

// Boundary behavior is exercised with actual widgets in gfx_ui/tests/declared_child_clip.rs,
// rather than asserting one particular emitted Rust spelling of the hit-test guard.
#[test]
fn conditional_child_clip_codegen_stays_linear_with_hierarchy_depth() {
    fn generated_render(depth: usize) -> String {
        let fields = (0..depth)
            .map(|i| format!("#[child] node{i}: Node{i},"))
            .collect::<String>();
        let input: DeriveInput = syn::parse_str(&format!("struct Test {{ {fields} }}")).unwrap();
        let mut hierarchy = format!("node{}", depth - 1);
        for i in (0..depth - 1).rev() {
            hierarchy = format!("node{i} {{ {hierarchy} }}");
        }
        let args: ComponentArgs = syn::parse_str(&format!("hierarchy: {hierarchy}")).unwrap();
        let generated = impl_component(
            args,
            &input,
            &crate::get_var_names(),
            &crate::get_rust_paths(true),
        )
        .unwrap()
        .to_string();
        let render =
            generated_method(&generated, "fn render (", "fn render_drag_preview (").to_owned();
        for i in 0..depth {
            assert_eq!(
                render
                    .matches(&format!("self . node{i} . render ("))
                    .count(),
                1,
                "node {i} duplicated in render code"
            );
        }
        render
    }
    let a = generated_render(10).len();
    let b = generated_render(20).len();
    let c = generated_render(40).len();
    assert!(b < a * 3, "10={a}, 20={b}");
    assert!(c < b * 3, "20={b}, 40={c}");
}
