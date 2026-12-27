use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    DeriveInput, Error, Field, Fields, Ident, Token, Type,
    parse::{Parse, ParseStream},
};

use crate::{component_args::Node, get_rust_paths, keyword::KeyWord};

pub(super) struct AppArgs {
    hierarchy: Node,
    args: Type,
}

impl Parse for AppArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut hierarchy = None;
        let mut args = None;
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![:]>()?;
            match key.to_string().as_str() {
                KeyWord::HIERARCHY => {
                    let value = input.parse::<Node>()?;
                    if hierarchy.replace(value).is_some() {
                        return Err(Error::new_spanned(key, "Duplicate `hierarchy` argument"));
                    }
                }
                KeyWord::ARGS => {
                    let value = input.parse::<Type>()?;
                    if args.replace(value).is_some() {
                        return Err(Error::new_spanned(key, "Duplicate `args` argument"));
                    }
                }
                _ => return Err(Error::new_spanned(key, "Unknown argument for #[app(...)]")),
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self {
            hierarchy: hierarchy.ok_or_else(|| {
                Error::new(input.span(), "Missing `hierarchy: ...` in #[app(...)]")
            })?,
            args: args
                .ok_or_else(|| Error::new(input.span(), "Missing `args: ...` in #[app(...)]"))?,
        })
    }
}

pub(super) fn generate_impl(
    internal: bool,
    input: &DeriveInput,
    args: &AppArgs,
) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let rust_paths = get_rust_paths(internal);
    let app_path = &rust_paths.app;
    let app_visitor_path = &rust_paths.app_visitor;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let fields = match &input.data {
        syn::Data::Struct(s) => match &s.fields {
            Fields::Named(f) => &f.named,
            _ => {
                return Err(Error::new_spanned(
                    input,
                    "#[app] only supports structs with named fields",
                ));
            }
        },
        _ => return Err(Error::new_spanned(input, "#[app] only supports structs")),
    };

    let field_names = fields
        .iter()
        .filter(|field| !is_state_field(field))
        .filter_map(|field| field.ident.clone())
        .collect::<Vec<_>>();
    let visit_calls = field_names.iter().map(|field_name| {
        quote! { v.visit(&mut self.#field_name)?; }
    });

    let root_crate = if internal {
        quote! { crate }
    } else {
        quote! { gfx_ui }
    };
    validate_hierarchy_fields(&args.hierarchy, &field_names)?;
    let root_window = &args.hierarchy.name;
    let init_args = &args.args;
    let close_match_tokens = generate_close_match_tokens(&args.hierarchy);

    Ok(quote! {
        impl #impl_generics #app_path for #name #ty_generics #where_clause
        {
            type Args<'a> = #init_args;

            fn init(
                &mut self,
                event_loop: &#root_crate::app::EventLoopHandle,
                async_executor: &#root_crate::utils::async_executor::AsyncExecutor,
                args: Self::Args<'_>,
            ) -> anyhow::Result<()> {
                self.#root_window.init(event_loop, async_executor, args)
            }

            fn visit<V: #app_visitor_path>(&mut self, v: &mut V) -> anyhow::Result<()> {
                #(#visit_calls)*
                Ok(())
            }

            fn close_window_by_id(
                &mut self,
                target_id: #root_crate::app::PlatformWindowId,
            ) -> anyhow::Result<()> {
                #close_match_tokens
                Ok(())
            }
        }
    })
}

fn validate_hierarchy_fields(hierarchy: &Node, struct_fields: &[Ident]) -> syn::Result<()> {
    let mut hierarchy_fields = hierarchy
        .all_field_names()
        .into_iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>();
    hierarchy_fields.sort();
    if let Some(duplicate) = hierarchy_fields
        .windows(2)
        .find(|pair| pair[0] == pair[1])
        .map(|pair| pair[0].clone())
    {
        return Err(Error::new(
            hierarchy.name.span(),
            format!("Window `{duplicate}` occurs more than once in app hierarchy"),
        ));
    }

    let mut struct_fields = struct_fields
        .iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>();
    struct_fields.sort();

    for field in &hierarchy_fields {
        if !struct_fields.iter().any(|name| name == field) {
            return Err(Error::new(
                hierarchy.name.span(),
                format!("Field `{field}` in hierarchy is not defined in App struct"),
            ));
        }
    }
    for field in &struct_fields {
        if !hierarchy_fields.iter().any(|name| name == field) {
            return Err(Error::new(
                hierarchy.name.span(),
                format!("Window field `{field}` is missing from app hierarchy"),
            ));
        }
    }
    Ok(())
}

fn generate_close_match_tokens(node: &Node) -> TokenStream {
    let name = &node.name;
    let close_subtree = generate_close_subtree_tokens(node);
    let child_matches = node.children.iter().map(generate_close_match_tokens);
    quote! {
        if self.#name.is_window_id(target_id) {
            #close_subtree
            return Ok(());
        }
        #(#child_matches)*
    }
}

fn generate_close_subtree_tokens(node: &Node) -> TokenStream {
    let name = &node.name;
    let close_children = node.children.iter().map(generate_close_subtree_tokens);
    quote! {
        #(#close_children)*
        self.#name.close();
    }
}

fn is_state_field(field: &Field) -> bool {
    field
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident(KeyWord::STATE))
}

pub(super) struct AppMacroInput {
    pub args: AppArgs,
    pub item: DeriveInput,
}

impl Parse for AppMacroInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let item: DeriveInput = input.parse()?;
        let args = crate::required_attribute(&item, KeyWord::APP)?.parse_args()?;
        Ok(Self { args, item })
    }
}

pub(super) fn strip_related_attrs(input: &DeriveInput) -> DeriveInput {
    let mut cloned = input.clone();
    cloned
        .attrs
        .retain(|attr| !attr.path().is_ident(KeyWord::APP));
    if let syn::Data::Struct(data) = &mut cloned.data
        && let Fields::Named(fields) = &mut data.fields
    {
        for field in &mut fields.named {
            field
                .attrs
                .retain(|attr| !attr.path().is_ident(KeyWord::STATE));
        }
    }
    cloned
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::{ImplItem, ItemImpl, parse_quote};

    #[test]
    fn declared_borrowed_args_initialize_only_the_hierarchy_root() {
        let input: DeriveInput = parse_quote! {
            struct Demo {
                root: Window<Root>,
                child: Window<Child>,
                #[state]
                counter: u32,
            }
        };
        let args =
            syn::parse_str::<AppArgs>("hierarchy: root { child }, args: &'a WindowConfiguration")
                .unwrap();
        let generated: ItemImpl = syn::parse2(generate_impl(false, &input, &args).unwrap())
            .expect("generated App implementation should parse");

        let args_type = generated
            .items
            .iter()
            .find_map(|item| match item {
                ImplItem::Type(item) if item.ident == "Args" => Some(&item.ty),
                _ => None,
            })
            .unwrap();
        assert_eq!(quote!(#args_type).to_string(), "& 'a WindowConfiguration");

        let init = generated
            .items
            .iter()
            .find_map(|item| match item {
                ImplItem::Fn(item) if item.sig.ident == "init" => Some(&item.block),
                _ => None,
            })
            .unwrap();
        let init = quote!(#init).to_string();
        assert!(init.contains("self . root . init"));
        assert!(!init.contains("self . child . init"));
    }

    #[test]
    fn app_args_require_an_explicit_argument_type() {
        let error = match syn::parse_str::<AppArgs>("hierarchy: window") {
            Ok(_) => panic!("missing args type should be rejected"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("Missing `args: ...`"));
    }

    #[test]
    fn every_window_field_must_appear_once_in_the_hierarchy() {
        let input: DeriveInput = parse_quote! {
            struct Demo {
                root: Window<Root>,
                child: Window<Child>,
            }
        };
        let missing = syn::parse_str::<AppArgs>("hierarchy: root, args: ()").unwrap();
        assert!(
            generate_impl(false, &input, &missing)
                .unwrap_err()
                .to_string()
                .contains("`child` is missing")
        );

        let duplicate =
            syn::parse_str::<AppArgs>("hierarchy: root { child child }, args: ()").unwrap();
        assert!(
            generate_impl(false, &input, &duplicate)
                .unwrap_err()
                .to_string()
                .contains("occurs more than once")
        );
    }
}
