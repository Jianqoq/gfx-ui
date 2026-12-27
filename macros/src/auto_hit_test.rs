use std::collections::{HashMap, HashSet};

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{
    FnArg, Ident, ItemFn, Pat, Token, bracketed,
    parse::{Parse, ParseStream},
    parse_quote,
};

use crate::{
    component::{FieldAttribute, FieldInfo, FieldOp},
    component_args::{ComponentArgs, Node},
    variables::RustPaths,
};

pub struct AutoHitTestArgs {
    pub hierarchy: Node,
    pub overlay: Vec<Ident>,
    pub clip: Vec<Ident>,
}

fn parse_ident_list(input: ParseStream) -> syn::Result<Vec<Ident>> {
    if input.peek(syn::token::Bracket) {
        let content;
        bracketed!(content in input);
        let mut result = Vec::new();
        while !content.is_empty() {
            result.push(content.parse::<Ident>()?);
            if content.peek(Token![,]) {
                content.parse::<Token![,]>()?;
            }
        }
        Ok(result)
    } else {
        Ok(vec![input.parse::<Ident>()?])
    }
}

impl Parse for AutoHitTestArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut hierarchy: Option<Node> = None;
        let mut overlay: Vec<Ident> = Vec::new();
        let mut clip: Vec<Ident> = Vec::new();

        while !input.is_empty() {
            let name: Ident = input.parse()?;
            input.parse::<Token![:]>()?;
            match name.to_string().as_str() {
                "hierarchy" => hierarchy = Some(input.parse()?),
                "overlay" => overlay.extend(parse_ident_list(input)?),
                "clip" => clip.extend(parse_ident_list(input)?),
                _ => return Err(syn::Error::new_spanned(name, "Unknown argument")),
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(Self {
            hierarchy: hierarchy
                .ok_or_else(|| syn::Error::new(input.span(), "Missing 'hierarchy: ...'"))?,
            overlay,
            clip,
        })
    }
}

fn get_typed_arg_ident(arg: &FnArg, err_msg: &str) -> syn::Result<Ident> {
    let FnArg::Typed(pat_ty) = arg else {
        return Err(syn::Error::new_spanned(arg, err_msg));
    };
    let Pat::Ident(pat_ident) = pat_ty.pat.as_ref() else {
        return Err(syn::Error::new_spanned(&pat_ty.pat, err_msg));
    };
    Ok(pat_ident.ident.clone())
}

fn push_field_op(field_info: &mut FieldInfo, op: FieldOp) {
    if !field_info.ops.contains(&op) {
        field_info.ops.push(op);
    }
}

pub fn impl_auto_hit_test(
    args: AutoHitTestArgs,
    mut func: ItemFn,
    rust_paths: &RustPaths,
) -> syn::Result<TokenStream2> {
    if func.sig.ident != "hit_test" {
        return Err(syn::Error::new_spanned(
            &func.sig.ident,
            "auto_hit_test can only be used on fn hit_test",
        ));
    }
    if func.sig.inputs.len() != 4 {
        return Err(syn::Error::new_spanned(
            &func.sig.inputs,
            "hit_test must have exactly 4 arguments: &self, result, pos, clip_region",
        ));
    }

    let inputs = func.sig.inputs.iter().collect::<Vec<_>>();
    let FnArg::Receiver(_) = inputs[0] else {
        return Err(syn::Error::new_spanned(
            inputs[0],
            "first argument of hit_test must be &self",
        ));
    };
    let result_ident = get_typed_arg_ident(inputs[1], "second argument must be result identifier")?;
    let pos_ident = get_typed_arg_ident(inputs[2], "third argument must be pos identifier")?;
    let clip_region_ident =
        get_typed_arg_ident(inputs[3], "fourth argument must be clip_region identifier")?;

    let all_field_names = args.hierarchy.all_field_names();
    let mut all_field_names_set = HashSet::new();
    for name in &all_field_names {
        all_field_names_set.insert(name.to_string());
    }

    for overlay_name in &args.overlay {
        if !all_field_names_set.contains(&overlay_name.to_string()) {
            return Err(syn::Error::new_spanned(
                overlay_name,
                "overlay field must exist in hierarchy",
            ));
        }
    }
    for clip_name in &args.clip {
        if !all_field_names_set.contains(&clip_name.to_string()) {
            return Err(syn::Error::new_spanned(
                clip_name,
                "clip field must exist in hierarchy",
            ));
        }
    }

    let mut field_infos: HashMap<Ident, FieldInfo> = HashMap::new();
    for name in all_field_names {
        field_infos.insert(
            name,
            FieldInfo {
                ty: parse_quote! { () },
                attribute: FieldAttribute::Child,
                ops: vec![],
            },
        );
    }
    for overlay_name in args.overlay {
        let field_info = field_infos
            .get_mut(&overlay_name)
            .expect("validated hierarchy overlay field");
        push_field_op(field_info, FieldOp::Overlay(0));
    }
    for clip_name in args.clip {
        let field_info = field_infos
            .get_mut(&clip_name)
            .expect("validated hierarchy clip field");
        push_field_op(field_info, FieldOp::Clip);
    }

    let component_args = ComponentArgs {
        hierarchy: args.hierarchy,
        initialize: None,
        prepare: None,
        after_prepare: None,
        teardown_events: None,
    }
    .resolve(&field_infos)?;

    let layout_helper_path = &rust_paths.layout_helper;
    let hit_test_body = component_args.hit_test(rust_paths);

    *func.block = parse_quote!({
        use #layout_helper_path;
        let result = #result_ident;
        let pos = #pos_ident;
        let clip_region = #clip_region_ident;
        #hit_test_body
    });

    Ok(quote! { #func })
}
