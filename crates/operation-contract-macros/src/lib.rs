//! The outer attribute emits tarpc's real service declaration and its contract.
//! It does not implement a transport, request scheduler, or dispatch loop.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{
    Attribute, Expr, FnArg, GenericArgument, ItemTrait, LitStr, Meta, Pat, Path, PathArguments,
    ReturnType, Token, TraitItem, Type, parse_macro_input, parse_quote, spanned::Spanned,
};

struct Options {
    companion: Path,
    derives: Vec<Path>,
}
impl Parse for Options {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut result = Self {
            companion: parse_quote!(::operation_contract),
            derives: Vec::new(),
        };
        while !input.is_empty() {
            if input.peek(Token![crate]) {
                input.parse::<Token![crate]>()?;
                input.parse::<Token![=]>()?;
                result.companion = input.parse()?;
            } else {
                let key: syn::Ident = input.parse()?;
                if key != "derive" {
                    return Err(syn::Error::new(key.span(), "expected crate or derive"));
                }
                input.parse::<Token![=]>()?;
                let content;
                syn::bracketed!(content in input);
                result
                    .derives
                    .extend(content.parse_terminated(Path::parse_mod_style, Token![,])?);
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(result)
    }
}

#[derive(Default)]
struct OperationOptions {
    definition: Option<Path>,
    exposures: Option<Path>,
    tool: Option<LitStr>,
    action: Option<LitStr>,
}

fn operation_options(attrs: &mut Vec<Attribute>) -> syn::Result<OperationOptions> {
    let mut result = OperationOptions::default();
    let mut count = 0;
    let mut retained = Vec::new();
    for attribute in std::mem::take(attrs) {
        if !attribute.path().is_ident("operation") {
            retained.push(attribute);
            continue;
        }
        count += 1;
        if count != 1 {
            return Err(syn::Error::new(
                attribute.span(),
                "duplicate operation attribute",
            ));
        }
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("definition") {
                if result.definition.is_some() {
                    return Err(meta.error("duplicate definition provider"));
                }
                result.definition = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("exposures") {
                if result.exposures.is_some() {
                    return Err(meta.error("duplicate exposure provider"));
                }
                result.exposures = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("tool") {
                if result.tool.is_some() {
                    return Err(meta.error("duplicate tool"));
                }
                result.tool = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("action") {
                if result.action.is_some() {
                    return Err(meta.error("duplicate action"));
                }
                result.action = Some(meta.value()?.parse()?);
            } else {
                return Err(meta.error("expected definition, exposures, tool, or action"));
            }
            Ok(())
        })?;
    }
    *attrs = retained;
    Ok(result)
}

/// Generate a real tarpc service plus `<Service>Contract` from one declaration.
///
/// Each async method takes exactly one `request` DTO and returns `Result<T, E>`.
/// All methods share E; E must implement `From<ContractError>`. Additional
/// `derive = [Path, ...]` entries apply to actual tarpc request/response enums.
/// `crate = path` selects a renamed/reexported operation-contract dependency.
#[proc_macro_attribute]
pub fn service(attribute: TokenStream, input: TokenStream) -> TokenStream {
    let options = parse_macro_input!(attribute as Options);
    let declaration = parse_macro_input!(input as ItemTrait);
    expand(options, declaration)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(options: Options, mut declaration: ItemTrait) -> syn::Result<Tokens> {
    let core = options.companion;
    if !declaration.generics.params.is_empty()
        || !declaration.supertraits.is_empty()
        || declaration.unsafety.is_some()
        || declaration.auto_token.is_some()
    {
        return Err(syn::Error::new(
            declaration.span(),
            "operation services cannot have generics, supertraits, unsafe, or auto",
        ));
    }
    let service = &declaration.ident;
    let contract = format_ident!("{}Contract", service);
    let request = format_ident!("{}Request", service);
    let response = format_ident!("{}Response", service);
    let vis = &declaration.vis;
    let mut registrations = Vec::new();
    let mut decoding = Vec::new();
    let mut responses = Vec::new();
    let mut error_type: Option<Type> = None;
    let mut variants = std::collections::BTreeSet::new();
    for item in &mut declaration.items {
        let TraitItem::Fn(method) = item else {
            return Err(syn::Error::new(
                item.span(),
                "operation services contain only async methods",
            ));
        };
        if method.default.is_some()
            || method.sig.asyncness.is_none()
            || method.sig.inputs.len() != 1
            || !method.sig.generics.params.is_empty()
            || method.sig.generics.where_clause.is_some()
            || method.sig.constness.is_some()
            || method.sig.unsafety.is_some()
            || method.sig.abi.is_some()
            || method.sig.variadic.is_some()
        {
            return Err(syn::Error::new(
                method.span(),
                "expected an async method with one request DTO and no default body",
            ));
        }
        if method
            .attrs
            .iter()
            .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
        {
            return Err(syn::Error::new(
                method.span(),
                "select exposure with a provider instead of conditional service methods",
            ));
        }
        let FnArg::Typed(argument) = &method.sig.inputs[0] else {
            return Err(syn::Error::new(
                method.span(),
                "service methods cannot take self",
            ));
        };
        let Pat::Ident(pattern) = argument.pat.as_ref() else {
            return Err(syn::Error::new(argument.span(), "expected request: Type"));
        };
        if pattern.ident != "request"
            || pattern.by_ref.is_some()
            || pattern.mutability.is_some()
            || pattern.subpat.is_some()
        {
            return Err(syn::Error::new(
                pattern.span(),
                "the single DTO argument must be named request",
            ));
        }
        let input_type = argument.ty.as_ref();
        let ReturnType::Type(_, output) = &method.sig.output else {
            return Err(syn::Error::new(method.span(), "expected Result<T, E>"));
        };
        let Type::Path(output) = output.as_ref() else {
            return Err(syn::Error::new(output.span(), "expected Result<T, E>"));
        };
        let segment = output
            .path
            .segments
            .last()
            .ok_or_else(|| syn::Error::new(output.span(), "expected Result<T, E>"))?;
        let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
            return Err(syn::Error::new(segment.span(), "expected Result<T, E>"));
        };
        let types: Vec<_> = arguments
            .args
            .iter()
            .filter_map(|arg| {
                if let GenericArgument::Type(ty) = arg {
                    Some(ty)
                } else {
                    None
                }
            })
            .collect();
        if segment.ident != "Result" || arguments.args.len() != 2 || types.len() != 2 {
            return Err(syn::Error::new(segment.span(), "expected Result<T, E>"));
        }
        let success = types[0];
        let error = types[1];
        if let Some(previous) = &error_type {
            if quote!(#previous).to_string() != quote!(#error).to_string() {
                return Err(syn::Error::new(
                    error.span(),
                    "all operations must use the same error type",
                ));
            }
        } else {
            error_type = Some(error.clone());
        }
        let operation = method.sig.ident.unraw().to_string();
        let variant_name = camel(&operation);
        if !variants.insert(variant_name.clone()) {
            return Err(syn::Error::new(
                method.sig.ident.span(),
                "operation names collide in tarpc's generated variant names",
            ));
        }
        let variant = format_ident!("{}", variant_name);
        let metadata = operation_options(&mut method.attrs)?;
        let docs = method
            .attrs
            .iter()
            .filter_map(|attribute| {
                if !attribute.path().is_ident("doc") {
                    return None;
                }
                let Meta::NameValue(value) = &attribute.meta else {
                    return None;
                };
                let Expr::Lit(value) = &value.value else {
                    return None;
                };
                let syn::Lit::Str(value) = &value.lit else {
                    return None;
                };
                Some(value.value().trim().to_string())
            })
            .collect::<Vec<_>>()
            .join("\n");
        let definition = if let Some(provider) = metadata.definition {
            quote! { #provider(#operation) }
        } else {
            quote! { #core::serde_json::json!({"name": #operation, "description": #docs, "inputSchema": #core::input_schema::<#input_type>(), "readOnly": false}) }
        };
        let insert_tool = metadata.tool.map(|tool| quote! { object.insert("tool".into(), #core::serde_json::Value::String(#tool.into())); });
        let insert_action = metadata.action.map(|action| quote! { object.insert("action".into(), #core::serde_json::Value::String(#action.into())); });
        let exposures = if let Some(provider) = metadata.exposures {
            quote! { #provider(#operation, &definition) }
        } else {
            quote! { #core::Surface::standard().into_iter().map(|surface| #core::Exposure::new(surface, #operation)).collect() }
        };
        registrations.push(quote! {
            {
                let mut definition = #definition;
                let object = definition.as_object_mut().ok_or_else(#core::ContractError::invalid_definition)?;
                object.insert("name".into(), #core::serde_json::Value::String(#operation.into()));
                #insert_tool
                #insert_action
                let exposures = #exposures;
                #core::Operation::new(#operation, #variant_name, definition, #core::output_schema::<#success>(), exposures)
            }
        });
        let decode = if is_json_value(input_type) {
            quote! { let request: #input_type = #core::JsonValue::from(prepared.request); }
        } else {
            quote! { let request: #input_type = #core::serde_json::from_value(prepared.request).map_err(|_| #core::ContractError::invalid_arguments())?; }
        };
        decoding.push(quote! {
            #operation => {
                #decode
                Ok(#request::#variant { request })
            }
        });
        let unwrap = if is_json_value(success) {
            quote! { result }
        } else {
            quote! {
                let value = result?;
                #core::serde_json::to_value(value).map(#core::JsonValue::from)
                    .map_err(|_| <#error as ::core::convert::From<#core::ContractError>>::from(#core::ContractError::invalid_response()))
            }
        };
        responses.push(quote! { #response::#variant(result) => { #unwrap } });
    }
    let error = error_type.ok_or_else(|| {
        syn::Error::new(
            service.span(),
            "an operation service needs at least one method",
        )
    })?;
    let additional_derives = options.derives;
    Ok(quote! {
        #[#core::tarpc::service(derive = [#core::serde::Serialize, #core::serde::Deserialize, #core::schemars::JsonSchema, #core::ts_rs::TS, #(#additional_derives),*])]
        #declaration

        /// Generated metadata and validation for the declared service.
        #vis struct #contract;
        impl #contract {
            pub fn try_registry() -> ::core::result::Result<&'static #core::Registry, &'static #core::ContractError> {
                static REGISTRY: ::std::sync::LazyLock<::core::result::Result<#core::Registry, #core::ContractError>> = ::std::sync::LazyLock::new(|| {
                    #core::Registry::new(::std::vec![#(#registrations),*])
                });
                REGISTRY.as_ref()
            }
            pub fn registry() -> &'static #core::Registry {
                Self::try_registry().expect("invalid operation contract definition")
            }
            pub fn prepare(surface: #core::Surface, tool: &str, arguments: #core::serde_json::Value) -> ::core::result::Result<#request, #core::ContractError> {
                let registry = Self::try_registry().map_err(::core::clone::Clone::clone)?;
                Self::decode_validated(registry.prepare(surface, tool, arguments)?)
            }
            pub fn decode(prepared: #core::PreparedCall) -> ::core::result::Result<#request, #core::ContractError> {
                Self::try_registry().map_err(::core::clone::Clone::clone)?.validate_prepared(&prepared)?;
                Self::decode_validated(prepared)
            }
            fn decode_validated(prepared: #core::PreparedCall) -> ::core::result::Result<#request, #core::ContractError> {
                match prepared.operation.as_str() {
                    #(#decoding),*,
                    _ => Err(#core::ContractError::invalid_arguments()),
                }
            }
            pub fn typescript() -> ::core::result::Result<::std::string::String, #core::ContractError> {
                Self::try_registry().map_err(::core::clone::Clone::clone)?;
                let mut types = #core::TypeScript::new();
                types.add::<#request>()?;
                types.add::<#response>()?;
                types.finish()
            }
            pub fn javascript_metadata() -> #core::serde_json::Value {
                Self::registry().javascript_metadata(#core::Surface::Javascript)
            }
            pub fn into_result(response: #response) -> ::core::result::Result<#core::JsonValue, #error> {
                match response { #(#responses),* }
            }
        }
    })
}

// Match tarpc-plugins 0.15's spelling exactly, including capitals in identifiers.
fn camel(name: &str) -> String {
    let mut result = String::new();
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

// The transparent companion wrapper is deliberately kept intact. Serializing
// it back through serde_json would rebuild large open JSON response trees.
fn is_json_value(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.qself.is_none()
        && path.path.segments.last().is_some_and(|segment| segment.ident == "JsonValue" && matches!(segment.arguments, PathArguments::None)))
}
