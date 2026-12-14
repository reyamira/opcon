use std::collections::BTreeSet;

use quote::{ToTokens, format_ident};
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, FnArg, GenericArgument, Ident, ItemTrait, Pat, Path, PathArguments, Result,
    ReturnType, TraitItem, TraitItemFn, Type, Visibility,
};

use super::{OperationOptions, operation_options};

pub(super) struct Service<'a> {
    pub core: &'a Path,
    pub vis: &'a Visibility,
    pub attrs: &'a [Attribute],
    pub name: &'a Ident,
    pub contract: Ident,
    pub request: Ident,
    pub response: Ident,
    pub methods: Vec<Method<'a>>,
}

pub(super) struct Method<'a> {
    pub name: &'a Ident,
    pub attrs: &'a [Attribute],
    pub is_async: bool,
    pub input: &'a Type,
    pub output: &'a Type,
    pub success: &'a Type,
    pub error: &'a Type,
    pub operation: String,
    pub variant: Ident,
    pub metadata: OperationOptions,
}

impl<'a> Service<'a> {
    pub fn parse(core: &'a Path, declaration: &'a mut ItemTrait) -> Result<Self> {
        if !declaration.generics.params.is_empty()
            || declaration.generics.where_clause.is_some()
            || !declaration.supertraits.is_empty()
            || declaration.unsafety.is_some()
            || declaration.auto_token.is_some()
        {
            return Err(Error::new(
                declaration.span(),
                "operation services cannot have generics, supertraits, unsafe, or auto",
            ));
        }
        let name = &declaration.ident;
        if declaration.items.is_empty() {
            return Err(Error::new(
                name.span(),
                "an operation service needs at least one method",
            ));
        }
        let mut methods = Vec::with_capacity(declaration.items.len());
        let mut variants = BTreeSet::new();
        let mut error_type = None;
        for item in &mut declaration.items {
            let TraitItem::Fn(method) = item else {
                return Err(Error::new(
                    item.span(),
                    "operation services contain only methods",
                ));
            };
            let method = Method::parse(method)?;
            if !variants.insert(method.variant.clone()) {
                return Err(Error::new(
                    method.name.span(),
                    "operation names collide in generated variant names",
                ));
            }
            let error = method.error.to_token_stream().to_string();
            if let Some(previous) = &error_type {
                if previous != &error {
                    return Err(Error::new(
                        method.error.span(),
                        "all operations must use the same error type",
                    ));
                }
            } else {
                error_type = Some(error);
            }
            methods.push(method);
        }
        Ok(Self {
            core,
            vis: &declaration.vis,
            attrs: &declaration.attrs,
            name,
            contract: format_ident!("{}Contract", name),
            request: format_ident!("{}Request", name),
            response: format_ident!("{}Response", name),
            methods,
        })
    }
}

impl<'a> Method<'a> {
    fn parse(method: &'a mut TraitItemFn) -> Result<Self> {
        let sig = &method.sig;
        if method.default.is_some()
            || sig.inputs.len() != 1
            || !sig.generics.params.is_empty()
            || sig.generics.where_clause.is_some()
            || sig.constness.is_some()
            || sig.unsafety.is_some()
            || sig.abi.is_some()
            || sig.variadic.is_some()
        {
            return Err(Error::new(
                method.span(),
                "expected a method with one request DTO and no default body",
            ));
        }
        if method
            .attrs
            .iter()
            .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
        {
            return Err(Error::new(
                method.span(),
                "select exposure with a provider instead of conditional service methods",
            ));
        }
        let FnArg::Typed(argument) = &sig.inputs[0] else {
            return Err(Error::new(
                method.span(),
                "service methods cannot take self",
            ));
        };
        let Pat::Ident(pattern) = argument.pat.as_ref() else {
            return Err(Error::new(argument.span(), "expected request: Type"));
        };
        if pattern.ident != "request"
            || pattern.by_ref.is_some()
            || pattern.mutability.is_some()
            || pattern.subpat.is_some()
        {
            return Err(Error::new(
                pattern.span(),
                "the single DTO argument must be named request",
            ));
        }
        let ReturnType::Type(_, output) = &sig.output else {
            return Err(Error::new(sig.span(), "expected Result<T, E>"));
        };
        let (success, error) = result_types(output)?;
        let operation = sig.ident.unraw().to_string();
        let variant = variant_name(&operation);
        let mut variant = syn::parse_str::<Ident>(&variant).map_err(|_| {
            Error::new(
                sig.ident.span(),
                "operation name cannot form a request variant",
            )
        })?;
        variant.set_span(sig.ident.span());
        let metadata = operation_options(&mut method.attrs)?;
        Ok(Self {
            name: &sig.ident,
            attrs: &method.attrs,
            is_async: sig.asyncness.is_some(),
            input: &argument.ty,
            output,
            success,
            error,
            operation,
            variant,
            metadata,
        })
    }
}

fn result_types(output: &Type) -> Result<(&Type, &Type)> {
    let invalid = || Error::new(output.span(), "expected Result<T, E>");
    let Type::Path(ty) = output else {
        return Err(invalid());
    };
    let segment = ty
        .path
        .segments
        .last()
        .filter(|s| s.ident == "Result")
        .ok_or_else(invalid)?;
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return Err(invalid());
    };
    let mut args = arguments.args.iter();
    match (args.next(), args.next(), args.next()) {
        (Some(GenericArgument::Type(success)), Some(GenericArgument::Type(error)), None) => {
            Ok((success, error))
        }
        _ => Err(invalid()),
    }
}

// Preserve the original wire spelling, including capitals inside identifiers.
fn variant_name(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    let mut upper = true;
    for ch in name.chars() {
        if ch == '_' {
            upper = true;
        } else if upper {
            result.extend(ch.to_uppercase());
            upper = false;
        } else {
            result.extend(ch.to_lowercase());
        }
    }
    result
}
