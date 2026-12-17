# rmcp adapter

Serve the tools of an existing `opcon::Registry` through an [rmcp](https://docs.rs/rmcp) server.
OpCon owns discovery, argument projection, validation, and result encoding.
The application keeps authorization, decoding, dispatch, cancellation, server info, and transport.

This module requires the core crate's optional `rmcp` feature.
Default builds do not enable it or depend on rmcp.

## Dependencies

```toml
[dependencies]
opcon = { version = "0.5", features = ["rmcp"] }
rmcp = { version = "3.14", features = ["server", "macros"] }
```

Add `transport-io` or another rmcp transport feature for your server.

## API

```rust,ignore
pub const CONTRACT_META: &str = "io.github.reyamira.opcon/contract";

pub struct Call {
    pub prepared: PreparedCall,
    pub context: rmcp::service::RequestContext<RoleServer>,
}

pub trait Host: Send + Sync + 'static {
    fn call(&self, call: Call) -> impl Future<Output = Result<CallToolResponse, ErrorData>> + Send;
}

router<S: Host>(&'static Registry, Surface) -> Result<ToolRouter<S>, ContractError>
reply<T: Into<Value>, E: Serialize>(Result<T, E>) -> CallToolResponse
```

`router` returns ordinary rmcp tool routes. Serve them with `#[rmcp::tool_handler]`,
or merge them with the application's own routes.

- **Discovery** uses the grouped `Registry::tools(surface)` definitions.
  Each tool carries the surface's `ContractIdentity` in `_meta[CONTRACT_META]`.
  A tool advertises `outputSchema` only when all its actions return one object-typed schema.
  MCP structured content must be an object.
- **Calls** go through `Registry::prepare`. Invalid arguments become an `isError`
  result with a structured `{code, message}` body, and the host is not called.
- **Pinning** is optional for clients. A call that sends `_meta[CONTRACT_META]`
  must match the server's identity exactly. Otherwise the result is `contract_mismatch`,
  and the host is not called.
- **The host** receives a prepared, unauthorized call.
  Use the generated `decode_authorized(call.prepared, policy)` to check the decoded request before dispatch.
  The policy can inspect the canonical operation and its arguments.
  `call.context.ct` is cancelled when the client cancels the request.
  The host can return any rmcp response, such as a task envelope.

`reply` encodes host results. Objects become structured content, strings become
text, and other JSON becomes JSON text. Errors use the same rule with `isError`.
A `JsonValue` result moves into the reply without re-serialization.

## Example

```rust,no_run
use opcon::{ContractError, Surface, rmcp::{Call, Host, reply, router}};
use rmcp::{ErrorData, ServerHandler, handler::server::router::tool::ToolRouter,
    model::{CallToolResponse, ServerCapabilities, ServerConfig}};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Job { title: String }

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Failure { code: String, message: String }

impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self {
        Self { code: error.code, message: error.message }
    }
}

#[opcon::service(typescript = false, tarpc = false)]
trait Jobs {
    fn enqueue(request: Job) -> Result<u32, Failure>;
}

#[derive(Clone)]
struct Server { router: ToolRouter<Self>, may_enqueue: bool }

impl Host for Server {
    async fn call(&self, call: Call) -> Result<CallToolResponse, ErrorData> {
        if !self.may_enqueue {
            let denied = Failure { code: "permission_denied".into(), message: "Not granted.".into() };
            return Ok(reply::<u32, _>(Err(denied)));
        }
        let response = match JobsContract::decode(call.prepared) {
            Ok(JobsRequest::Enqueue { request }) => JobsResponse::Enqueue(Ok(request.title.len() as u32)),
            Err(error) => return Ok(reply::<u32, _>(Err(Failure::from(error)))),
        };
        Ok(reply(JobsContract::into_result(response)))
    }
}

#[rmcp::tool_handler(router = self.router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

let server = Server {
    router: router(JobsContract::registry(), Surface::Mcp).unwrap(),
    may_enqueue: false,
};
# drop(server);
```
