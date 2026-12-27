use syn::{Attribute, Field, Meta, Token, parse_quote, punctuated::Punctuated};

/// Only conditional presence belongs on generated statements and constructor members.
/// Other field attributes, including conditional documentation/lints, stay on the declaration.
pub(super) fn for_field(field: &Field) -> syn::Result<Vec<Attribute>> {
    let mut conditions = Vec::new();
    for attribute in &field.attrs {
        if let Some(condition) = presence(&attribute.meta)? {
            conditions.push(parse_quote!(#[#condition]));
        }
    }
    Ok(conditions)
}

fn presence(meta: &Meta) -> syn::Result<Option<Meta>> {
    if meta.path().is_ident("cfg") {
        return Ok(Some(meta.clone()));
    }
    if !meta.path().is_ident("cfg_attr") {
        return Ok(None);
    }
    let Meta::List(list) = meta else {
        return Err(syn::Error::new_spanned(
            meta,
            "cfg_attr requires a predicate and attributes",
        ));
    };
    let mut arguments = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?
        .into_iter();
    let predicate = arguments
        .next()
        .ok_or_else(|| syn::Error::new_spanned(meta, "cfg_attr requires a predicate"))?;
    let mut conditions = Vec::new();
    for argument in arguments {
        if let Some(condition) = presence(&argument)? {
            conditions.push(condition);
        }
    }
    Ok((!conditions.is_empty()).then(|| parse_quote!(cfg_attr(#predicate, #(#conditions),*))))
}
