use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Data, DeriveInput, Expr, Field, Fields, Generics, Ident, LitStr, Token, Type, WhereClause,
    parse::{Parse, ParseStream},
    parse_quote,
};

struct WidgetTraceArgs {
    name: Option<LitStr>,
}

impl Parse for WidgetTraceArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self { name: None });
        }
        let key: Ident = input.parse()?;
        if key != "name" {
            return Err(syn::Error::new_spanned(key, "expected `name = \"...\"`"));
        }
        input.parse::<Token![=]>()?;
        let name: LitStr = input.parse()?;
        Ok(Self { name: Some(name) })
    }
}

pub(crate) fn trace_field_name(field: &Field) -> syn::Result<Option<String>> {
    for attr in &field.attrs {
        if !attr.path().is_ident("widget_trace") {
            continue;
        }
        return match &attr.meta {
            syn::Meta::Path(_) => Ok(field.ident.as_ref().map(ToString::to_string)),
            syn::Meta::List(_) => {
                let args = attr.parse_args::<WidgetTraceArgs>()?;
                Ok(Some(
                    args.name
                        .map(|name| name.value())
                        .or_else(|| field.ident.as_ref().map(ToString::to_string))
                        .ok_or_else(|| {
                            syn::Error::new_spanned(
                                field,
                                "`#[widget_trace]` only supports named fields",
                            )
                        })?,
                ))
            }
            syn::Meta::NameValue(_) => Err(syn::Error::new_spanned(
                attr,
                "use `#[widget_trace]` or `#[widget_trace(name = \"...\")]`",
            )),
        };
    }
    Ok(None)
}

fn add_field_bounds(
    generics: &mut Generics,
    field_types: impl IntoIterator<Item = Type>,
) -> &WhereClause {
    let where_clause = generics.make_where_clause();
    for ty in field_types {
        where_clause
            .predicates
            .push(parse_quote!(#ty: gfx_ui::build::WidgetTraceField));
    }
    where_clause
}

pub fn impl_widget_trace(input: &DeriveInput) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => &fields.named,
            _ => {
                return Err(syn::Error::new_spanned(
                    input,
                    "WidgetTrace only supports structs with named fields",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new_spanned(
                input,
                "WidgetTrace only supports structs",
            ));
        }
    };

    let traced_fields = fields
        .iter()
        .map(|field| {
            Ok::<_, syn::Error>((
                field.ident.clone(),
                field.ty.clone(),
                trace_field_name(field)?,
            ))
        })
        .collect::<syn::Result<Vec<_>>>()?;

    let mut impl_generics = input.generics.clone();
    let traced_types = traced_fields
        .iter()
        .filter_map(|(_, ty, trace_name)| trace_name.as_ref().map(|_| ty.clone()))
        .collect::<Vec<_>>();
    add_field_bounds(&mut impl_generics, traced_types);

    let mut field_impl_generics = impl_generics.clone();
    let (_, self_ty_generics, _) = input.generics.split_for_impl();
    field_impl_generics
        .make_where_clause()
        .predicates
        .push(parse_quote!(#name #self_ty_generics: gfx_ui::build::Widget));
    let (field_impl_generics, field_ty_generics, field_where_clause) =
        field_impl_generics.split_for_impl();
    let (impl_generics, ty_generics, where_clause) = impl_generics.split_for_impl();
    let collect_stmts = traced_fields
        .iter()
        .filter_map(|(field_ident, _, trace_name)| {
            let field_ident = field_ident.as_ref()?;
            let trace_name = trace_name.as_ref()?;
            let trace_expr: Expr = parse_quote!(format!("{current_trace}.{}", #trace_name));
            Some(quote! {
                let field_trace = #trace_expr;
                gfx_ui::build::WidgetTraceField::collect_widget_trace_field(
                    &self.#field_ident,
                    traces,
                    &field_trace,
                );
            })
        });
    let structure_stmts = traced_fields
        .iter()
        .filter_map(|(field_ident, _, trace_name)| {
            let field_ident = field_ident.as_ref()?;
            let trace_name = trace_name.as_ref()?;
            Some(quote! {
                structure.record_label(#trace_name);
                gfx_ui::build::WidgetTraceField::collect_widget_trace_structure(
                    &self.#field_ident,
                    structure,
                );
            })
        });
    let visit_stmts = traced_fields
        .iter()
        .filter_map(|(field_ident, _, trace_name)| {
            let field_ident = field_ident.as_ref()?;
            trace_name.as_ref()?;
            Some(quote! {
                gfx_ui::build::WidgetTraceField::visit_widget_trace_field_mut(
                    &mut self.#field_ident,
                    visitor,
                );
                if visitor.is_complete() {
                    return;
                }
            })
        })
        .collect::<Vec<_>>();
    let visit_node_method = quote! {
        fn visit_widget_trace_children_mut<__Visitor: gfx_ui::build::WidgetTraceMutVisitor>(
            &mut self,
            visitor: &mut __Visitor,
        ) {
            #(#visit_stmts)*
        }
    };
    let visit_field_method = quote! {
        fn visit_widget_trace_field_mut<__Visitor: gfx_ui::build::WidgetTraceMutVisitor>(
            &mut self,
            visitor: &mut __Visitor,
        ) {
            gfx_ui::build::WidgetTraceCollect::visit_widget_trace_mut(self, visitor);
        }
    };

    Ok(quote! {
        impl #impl_generics gfx_ui::build::WidgetTraceNode for #name #ty_generics #where_clause {
            fn collect_widget_trace_children(
                &self,
                traces: &mut Vec<gfx_ui::build::WidgetTrace>,
                current_trace: &str,
            ) {
                #(#collect_stmts)*
            }

            fn collect_widget_trace_structure(
                &self,
                structure: &mut gfx_ui::build::WidgetTraceStructure,
            ) {
                #(#structure_stmts)*
            }

            fn widget_trace_source(&self) -> gfx_ui::build::WidgetSource {
                gfx_ui::build::WidgetSource::new(file!(), line!(), column!())
            }

            #visit_node_method
        }

        impl #field_impl_generics gfx_ui::build::WidgetTraceField for #name #field_ty_generics #field_where_clause {
            fn collect_widget_trace_field(
                &self,
                traces: &mut Vec<gfx_ui::build::WidgetTrace>,
                current_trace: &str,
            ) {
                gfx_ui::build::WidgetTraceCollect::collect_widget_trace_into(
                    self,
                    traces,
                    current_trace,
                );
            }


            fn collect_widget_trace_structure(
                &self,
                structure: &mut gfx_ui::build::WidgetTraceStructure,
            ) {
                structure.record_widget(gfx_ui::build::Widget::id(self));
                gfx_ui::build::WidgetTraceNode::collect_widget_trace_structure(self, structure);
            }
            #visit_field_method
        }
    })
}
