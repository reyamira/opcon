use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use super::Service;

pub(super) fn expand(service: &Service<'_>, asynchronous: bool) -> TokenStream {
    let Service {
        name,
        vis,
        attrs,
        contract,
        request,
        response,
        methods,
        ..
    } = service;
    let (handler, dispatch) = if asynchronous {
        (
            format_ident!("{}Async", name),
            quote!(async fn dispatch_async),
        )
    } else {
        (format_ident!("{}Sync", name), quote!(fn dispatch_sync))
    };
    let docs = attrs.iter().filter(|attr| attr.path().is_ident("doc"));
    let declarations = methods.iter().map(|method| {
        let (name, input, output) = (method.name, method.input, method.output);
        let docs = method
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("doc"));
        let async_token = (asynchronous && method.is_async).then(|| quote!(async));
        quote! {
            #(#docs)*
            #async_token fn #name(&mut self, request: #input) -> #output;
        }
    });
    let arms = methods.iter().map(|method| {
        let (name, variant) = (method.name, &method.variant);
        let await_token = (asynchronous && method.is_async).then(|| quote!(.await));
        quote! {
            #request::#variant { request } => #response::#variant(#handler::#name(handler, request)#await_token)
        }
    });
    quote! {
        /// Local handlers for the declared operations.
        #(#docs)*
        #[allow(async_fn_in_trait)]
        #vis trait #handler {
            #(#declarations)*
        }

        impl #contract {
            /// Call the handler directly. Validate and authorize the request before dispatch.
            pub #dispatch(handler: &mut (impl #handler + ?Sized), request: #request) -> #response {
                match request { #(#arms),* }
            }
        }
    }
}
