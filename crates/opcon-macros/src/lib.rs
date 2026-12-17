//! One operation declaration supplies the contract, local handlers, and optional RPC adapter.

mod local;
mod model;
#[cfg(feature = "tarpc")]
mod tarpc;

use model::Service;
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{
    Attribute, Expr, ItemTrait, LitBool, LitStr, Meta, Path, PathArguments, Token, Type,
    parse_macro_input, parse_quote, spanned::Spanned,
};

struct Options {
    companion: Path,
    derives: Vec<Path>,
    sync: bool,
    tarpc: Option<LitBool>,
    typescript: Option<LitBool>,
}
impl Parse for Options {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut result = Self {
            companion: parse_quote!(::opcon),
            derives: Vec::new(),
            sync: false,
            tarpc: None,
            typescript: None,
        };
        while !input.is_empty() {
            if input.peek(Token![crate]) {
                input.parse::<Token![crate]>()?;
                input.parse::<Token![=]>()?;
                result.companion = input.parse()?;
            } else {
                let key: syn::Ident = input.parse()?;
                if key == "sync" {
                    if result.sync {
                        return Err(syn::Error::new(key.span(), "duplicate sync option"));
                    }
                    result.sync = true;
                } else if key == "derive" {
                    input.parse::<Token![=]>()?;
                    let content;
                    syn::bracketed!(content in input);
                    result
                        .derives
                        .extend(content.parse_terminated(Path::parse_mod_style, Token![,])?);
                } else if key == "typescript" || key == "tarpc" {
                    let (option, enabled) = if key == "typescript" {
                        (&mut result.typescript, cfg!(feature = "typescript"))
                    } else {
                        (&mut result.tarpc, cfg!(feature = "tarpc"))
                    };
                    if option.is_some() {
                        return Err(syn::Error::new(
                            key.span(),
                            format!("duplicate {key} option"),
                        ));
                    }
                    input.parse::<Token![=]>()?;
                    let value: LitBool = input.parse()?;
                    if value.value && !enabled {
                        return Err(syn::Error::new(
                            key.span(),
                            format!("enable OpCon's `{key}` feature first"),
                        ));
                    }
                    *option = Some(value);
                } else {
                    return Err(syn::Error::new(
                        key.span(),
                        "expected crate, derive, sync, tarpc, or typescript",
                    ));
                }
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

/// Generate typed request and response enums and a `<Service>Contract`.
///
/// Each method takes one `request` DTO and returns `Result<T, E>` with a shared
/// error type. Plain methods generate `<Service>Sync` and `dispatch_sync`.
/// If any method is async, implement `<Service>Async` and use `dispatch_async`.
/// `sync` adds a synchronous alternative to an async declaration.
///
/// `operation_name` identifies a typed request by its canonical operation.
/// `prepare_authorized` and `decode_authorized` run host policy once after
/// validation and typed decoding. They return the request without dispatching it.
///
/// The `tarpc` feature also supplies RPC clients and servers for all-async
/// declarations. The `typescript` feature adds TS derives and `typescript()`.
/// Use `tarpc = false` or `typescript = false` to opt out per service.
/// `derive = [Path, ...]` adds derives to both enums. `crate = path` selects
/// a renamed or re-exported `opcon` dependency.
#[proc_macro_attribute]
pub fn service(attribute: TokenStream, input: TokenStream) -> TokenStream {
    let options = parse_macro_input!(attribute as Options);
    let declaration = parse_macro_input!(input as ItemTrait);
    expand(options, declaration)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(options: Options, mut declaration: ItemTrait) -> syn::Result<Tokens> {
    let service = Service::parse(&options.companion, &mut declaration)?;
    let has_async = service.methods.iter().any(|m| m.is_async);
    let mut tokens = contract(&service, &options);
    tokens.extend(local::expand(&service, has_async));
    if has_async && options.sync {
        tokens.extend(local::expand(&service, false));
    }
    #[cfg(feature = "tarpc")]
    if options.tarpc.as_ref().is_none_or(|flag| flag.value) {
        if service.methods.iter().all(|m| m.is_async) {
            tokens.extend(tarpc::expand(&service)?);
        } else if let Some(flag) = options.tarpc {
            return Err(syn::Error::new(
                flag.span(),
                "tarpc requires all methods to be async",
            ));
        }
    }
    Ok(tokens)
}

fn contract(service: &Service<'_>, options: &Options) -> Tokens {
    let Service {
        core,
        vis,
        request,
        response,
        contract,
        methods,
        ..
    } = service;
    let error = methods[0].error;
    let mut registrations = Vec::new();
    let mut decoding = Vec::new();
    let mut responses = Vec::new();
    for method in methods {
        let model::Method {
            operation,
            variant,
            metadata,
            input: input_type,
            success,
            ..
        } = method;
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
        let definition = if let Some(provider) = &metadata.definition {
            quote! { #provider(#operation) }
        } else {
            quote! { #core::serde_json::json!({"name": #operation, "description": #docs, "inputSchema": #core::input_schema::<#input_type>(), "readOnly": false}) }
        };
        let insert_tool = metadata.tool.as_ref().map(|tool| quote! { object.insert("tool".into(), #core::serde_json::Value::String(#tool.into())); });
        let insert_action = metadata.action.as_ref().map(|action| quote! { object.insert("action".into(), #core::serde_json::Value::String(#action.into())); });
        let exposures = if let Some(provider) = &metadata.exposures {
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
                #core::Operation::new(#operation, ::core::stringify!(#variant), definition, #core::output_schema::<#success>(), exposures)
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
    let typescript = options
        .typescript
        .as_ref()
        .map_or(cfg!(feature = "typescript"), |flag| flag.value);
    let ts_derive = typescript.then(|| quote! { #[derive(#core::ts_rs::TS)] });
    let ts_export = typescript.then(|| quote! {
        pub fn typescript() -> ::core::result::Result<::std::string::String, #core::ContractError> {
            Self::try_registry().map_err(::core::clone::Clone::clone)?;
            let mut types = #core::TypeScript::new();
            types.add::<#request>()?;
            types.add::<#response>()?;
            types.finish()
        }
    });
    let additional_derives = &options.derives;
    let derives = quote! {
        #[allow(missing_docs)]
        #[derive(Debug, #core::serde::Serialize, #core::serde::Deserialize, #core::schemars::JsonSchema, #(#additional_derives),*)]
        #ts_derive
    };
    let requests = methods.iter().map(|m| {
        let (variant, input) = (&m.variant, m.input);
        quote! { #variant { request: #input } }
    });
    let operation_names = methods.iter().map(|m| {
        let (variant, operation) = (&m.variant, &m.operation);
        quote! { #request::#variant { .. } => #operation }
    });
    let responses_enum = methods.iter().map(|m| {
        let (variant, output) = (&m.variant, m.output);
        quote! { #variant(#output) }
    });
    quote! {
        /// Typed operation requests.
        #derives
        #vis enum #request { #(#requests),* }

        /// Typed operation results, including handler errors.
        #derives
        #vis enum #response { #(#responses_enum),* }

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
            /// Return the canonical operation, independent of its surface tool or action.
            pub fn operation_name(request: &#request) -> &'static str {
                match request { #(#operation_names),* }
            }
            pub fn prepare(surface: #core::Surface, tool: &str, arguments: #core::serde_json::Value) -> ::core::result::Result<#request, #core::ContractError> {
                let registry = Self::try_registry().map_err(::core::clone::Clone::clone)?;
                Self::decode_validated(registry.prepare(surface, tool, arguments)?)
            }
            pub fn decode(prepared: #core::PreparedCall) -> ::core::result::Result<#request, #core::ContractError> {
                Self::try_registry().map_err(::core::clone::Clone::clone)?.validate_prepared(&prepared)?;
                Self::decode_validated(prepared)
            }
            /// Validate and decode surface arguments, then call host policy exactly once.
            ///
            /// Policy sees the canonical typed request, including exposure transformations.
            /// Contract failures skip policy. Denial returns the host error without dispatch.
            pub fn prepare_authorized<__OpconAuthorizationError>(
                surface: #core::Surface,
                tool: &str,
                arguments: #core::serde_json::Value,
                authorize: impl ::core::ops::FnOnce(&#request) -> ::core::result::Result<(), __OpconAuthorizationError>,
            ) -> ::core::result::Result<#request, #core::AuthorizationError<__OpconAuthorizationError>> {
                Self::authorize_decoded(Self::prepare(surface, tool, arguments)?, authorize)
            }
            /// Revalidate and decode a prepared call, then call host policy exactly once.
            ///
            /// Contract failures skip policy. Denial returns the host error without dispatch.
            /// As with `decode`, surface exposure checks belong to `prepare`.
            pub fn decode_authorized<__OpconAuthorizationError>(
                prepared: #core::PreparedCall,
                authorize: impl ::core::ops::FnOnce(&#request) -> ::core::result::Result<(), __OpconAuthorizationError>,
            ) -> ::core::result::Result<#request, #core::AuthorizationError<__OpconAuthorizationError>> {
                Self::authorize_decoded(Self::decode(prepared)?, authorize)
            }
            fn authorize_decoded<__OpconAuthorizationError>(
                request: #request,
                authorize: impl ::core::ops::FnOnce(&#request) -> ::core::result::Result<(), __OpconAuthorizationError>,
            ) -> ::core::result::Result<#request, #core::AuthorizationError<__OpconAuthorizationError>> {
                authorize(&request).map_err(#core::AuthorizationError::Denied)?;
                ::core::result::Result::Ok(request)
            }
            fn decode_validated(prepared: #core::PreparedCall) -> ::core::result::Result<#request, #core::ContractError> {
                match prepared.operation.as_str() {
                    #(#decoding),*,
                    _ => Err(#core::ContractError::invalid_arguments()),
                }
            }
            #ts_export
            pub fn manifest(surface: #core::Surface) -> #core::Manifest {
                Self::registry().manifest(surface)
            }
            pub fn into_result(response: #response) -> ::core::result::Result<#core::JsonValue, #error> {
                match response { #(#responses),* }
            }
        }
    }
}

// The transparent companion wrapper is deliberately kept intact. Serializing
// it back through serde_json would rebuild large open JSON response trees.
fn is_json_value(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.qself.is_none()
        && path.path.segments.last().is_some_and(|segment| segment.ident == "JsonValue" && matches!(segment.arguments, PathArguments::None)))
}
