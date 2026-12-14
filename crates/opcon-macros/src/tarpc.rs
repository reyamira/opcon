use super::Service;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

pub(super) fn expand(service: &Service<'_>) -> syn::Result<TokenStream> {
    let Service {
        core,
        vis,
        attrs,
        name,
        request,
        response,
        methods,
        ..
    } = service;
    for method in methods {
        if matches!(method.operation.as_str(), "new" | "serve") {
            return Err(syn::Error::new(
                method.name.span(),
                "method conflicts with tarpc's generated `new` or `serve`; rename it or use `tarpc = false`",
            ));
        }
    }
    let stub = format_ident!("{}Stub", name);
    let client = format_ident!("{}Client", name);
    let server = format_ident!("Serve{}", name);

    let declarations = methods.iter().map(|method| {
        let (name, attrs, input, output) =
            (method.name, method.attrs, method.input, method.output);
        quote! {
            #(#attrs)*
            async fn #name(self, context: #core::tarpc::context::Context, request: #input) -> #output;
        }
    });
    let names = methods.iter().map(|method| {
        let variant = &method.variant;
        let label = format!("{name}.{}", method.name);
        quote! { #request::#variant { .. } => #label }
    });
    let dispatch = methods.iter().map(|method| {
        let method_name = method.name;
        let variant = &method.variant;
        quote! {
            #request::#variant { request } => {
                ::core::result::Result::Ok(#response::#variant(
                    #name::#method_name(self.service, context, request).await
                ))
            }
        }
    });
    let mismatch = (methods.len() > 1).then(|| {
        quote! {
            _ => ::core::unreachable!("RPC response does not match its request"),
        }
    });
    let calls = methods.iter().map(|method| {
        let (name, attrs, input, output, variant) = (
            method.name,
            method.attrs,
            method.input,
            method.output,
            &method.variant,
        );
        quote! {
            #(#attrs)*
            #vis fn #name(&self, context: #core::tarpc::context::Context, request: #input)
                -> impl ::core::future::Future<
                    Output = ::core::result::Result<#output, #core::tarpc::client::RpcError>
                > + '_
            {
                let response = self.0.call(context, #request::#variant { request });
                async move {
                    match response.await? {
                        #response::#variant(value) => ::core::result::Result::Ok(value),
                        #mismatch
                    }
                }
            }
        }
    });

    Ok(quote! {
        #(#attrs)*
        #[allow(async_fn_in_trait)]
        #vis trait #name: ::core::marker::Sized {
            #(#declarations)*

            /// Wraps this service for tarpc request execution.
            fn serve(self) -> #server<Self> {
                #server { service: self }
            }
        }

        impl #core::tarpc::RequestName for #request {
            fn name(&self) -> &str {
                match self { #(#names),* }
            }
        }

        /// A tarpc stub with this service's request and response types.
        #vis trait #stub: #core::tarpc::client::stub::Stub<Req = #request, Resp = #response> {}

        impl<__OpconStub> #stub for __OpconStub
        where
            __OpconStub: #core::tarpc::client::stub::Stub<Req = #request, Resp = #response>,
        {}

        /// Adapts a service implementation to tarpc's server interface.
        #[derive(Clone)]
        #vis struct #server<__OpconService> {
            service: __OpconService,
        }

        impl<__OpconService: #name> #core::tarpc::server::Serve for #server<__OpconService> {
            type Req = #request;
            type Resp = #response;

            async fn serve(self, context: #core::tarpc::context::Context, request: #request)
                -> ::core::result::Result<#response, #core::tarpc::ServerError>
            {
                match request { #(#dispatch),* }
            }
        }

        /// Sends typed service requests through a tarpc stub.
        #[derive(Clone, Debug)]
        #vis struct #client<
            __OpconStub = #core::tarpc::client::Channel<#request, #response>
        >(__OpconStub);

        impl #client {
            /// Creates a client and the dispatch future that drives its transport.
            #vis fn new<__OpconTransport>(
                config: #core::tarpc::client::Config,
                transport: __OpconTransport,
            ) -> #core::tarpc::client::NewClient<
                Self,
                #core::tarpc::client::RequestDispatch<#request, #response, __OpconTransport>,
            >
            where
                __OpconTransport: #core::tarpc::Transport<
                    #core::tarpc::ClientMessage<#request>,
                    #core::tarpc::Response<#response>,
                >,
            {
                let #core::tarpc::client::NewClient { client, dispatch } =
                    #core::tarpc::client::new(config, transport);
                #core::tarpc::client::NewClient { client: Self(client), dispatch }
            }
        }

        impl<__OpconStub> ::core::convert::From<__OpconStub> for #client<__OpconStub>
        where
            __OpconStub: #stub,
        {
            fn from(stub: __OpconStub) -> Self {
                Self(stub)
            }
        }

        impl<__OpconStub> #client<__OpconStub>
        where
            __OpconStub: #stub,
        {
            #(#calls)*
        }
    })
}
