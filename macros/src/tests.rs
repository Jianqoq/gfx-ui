use super::*;
use quote::quote;

#[test]
fn function_like_inputs_reject_missing_malformed_and_duplicate_component_attributes() {
    for input in [
        quote!(
            #[component(unknown: root)]
            struct Root {
                root: Rect,
            }
        ),
        quote!(
            struct Root {
                root: Rect,
            }
        ),
        quote!(
            #[component(hierarchy: root)]
            #[component(hierarchy: root)]
            struct Root {
                root: Rect,
            }
        ),
    ] {
        assert!(syn::parse2::<ComponentMacroInput>(input).is_err());
    }
    assert!(
        syn::parse2::<ComponentMacroInput>(quote!(
            #[component(hierarchy: root)]
            struct Root {
                #[child]
                root: Rect,
            }
        ))
        .is_ok()
    );
}

#[test]
fn function_like_inputs_require_one_valid_app_attribute() {
    for input in [
        quote!(
            struct App {
                window: Window<Root>,
            }
        ),
        quote!(
            #[app(hierarchy: window, args: ())]
            #[app(hierarchy: window, args: ())]
            struct App {
                window: Window<Root>,
            }
        ),
        quote!(
            #[app(hierarchy: window)]
            struct App {
                window: Window<Root>,
            }
        ),
    ] {
        assert!(syn::parse2::<AppMacroInput>(input).is_err());
    }
    assert!(
        syn::parse2::<AppMacroInput>(quote!(
            #[app(hierarchy: window, args: ())]
            struct App {
                window: Window<Root>,
            }
        ))
        .is_ok()
    );
}
