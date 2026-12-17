#![doc = include_str!("../RMCP.md")]

use crate::{ContractError, ContractIdentity, PreparedCall, Registry, Surface};
use ::rmcp::{
    ErrorData, RoleServer,
    handler::server::{
        router::tool::{ToolRoute, ToolRouter},
        tool::ToolCallContext,
    },
    model::{CallToolResponse, CallToolResult, ContentBlock, JsonObject, MetaObject, Tool},
    service::RequestContext,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, sync::Arc};

/// `_meta` key for the [`ContractIdentity`] on each tool and, optionally, on calls.
pub const CONTRACT_META: &str = "io.github.reyamira.opcon/contract";

/// A call that passed exposure and canonical validation. It is not authorized.
pub struct Call {
    /// Authorize `prepared.operation`, then decode with the generated contract.
    pub prepared: PreparedCall,
    /// The rmcp request context: cancellation token `ct`, peer, `_meta`, and extensions.
    pub context: RequestContext<RoleServer>,
}

/// The application side of the adapter: authorization, decoding, dispatch, and cancellation.
pub trait Host: Send + Sync + 'static {
    fn call(&self, call: Call) -> impl Future<Output = Result<CallToolResponse, ErrorData>> + Send;
}

/// Tool routes for every tool the registry exposes on `surface`.
///
/// Merge the result with other rmcp routes or serve it with `#[rmcp::tool_handler]`.
pub fn router<S: Host>(
    registry: &'static Registry,
    surface: Surface,
) -> Result<ToolRouter<S>, ContractError> {
    let manifest = registry.manifest(surface);
    let identity = manifest.identity();
    let meta = MetaObject(JsonObject::from_iter([(
        CONTRACT_META.to_owned(),
        serde_json::to_value(&identity).map_err(|_| ContractError::invalid_definition())?,
    )]));
    let outputs = output_schemas(&manifest.operations);
    let route = Arc::new(Route { registry, identity });
    let mut router = ToolRouter::new();
    for definition in manifest.tools {
        let mut tool: Tool =
            serde_json::from_value(definition).map_err(|_| ContractError::invalid_definition())?;
        tool.output_schema = outputs
            .get(tool.name.as_ref())
            .copied()
            .flatten()
            .and_then(Value::as_object)
            .map(|schema| Arc::new(schema.clone()));
        tool.meta = Some(meta.clone());
        let route = route.clone();
        router.add_route(ToolRoute::new_dyn(tool, move |context| {
            Box::pin(route.clone().call(context))
        }));
    }
    Ok(router)
}

/// MCP encoding of a host result.
///
/// Objects become structured content, strings become text, and other JSON
/// becomes JSON text. Errors use the same encoding with `isError`, so a
/// serialized `{code, message}` failure stays machine readable.
pub fn reply<T: Into<Value>, E: Serialize>(result: Result<T, E>) -> CallToolResponse {
    let (value, is_error) = match result {
        Ok(value) => (value.into(), false),
        Err(error) => (
            serde_json::to_value(error).unwrap_or_else(|_| {
                serde_json::to_value(ContractError::invalid_response())
                    .expect("contract errors serialize")
            }),
            true,
        ),
    };
    let text = |text: String| {
        let content = vec![ContentBlock::text(text)];
        if is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
    };
    match value {
        Value::Object(_) if is_error => CallToolResult::structured_error(value),
        Value::Object(_) => CallToolResult::structured(value),
        Value::String(value) => text(value),
        other => text(other.to_string()),
    }
    .into()
}

struct Route {
    registry: &'static Registry,
    identity: ContractIdentity,
}

impl Route {
    async fn call<S: Host>(
        self: Arc<Self>,
        context: ToolCallContext<'_, S>,
    ) -> Result<CallToolResponse, ErrorData> {
        let ToolCallContext {
            request_context,
            service,
            name,
            arguments,
            ..
        } = context;
        // A client that pins a contract must not reach the host after drift.
        if let Some(pinned) = request_context.meta.get(CONTRACT_META)
            && !ContractIdentity::deserialize(pinned).is_ok_and(|pinned| pinned == self.identity)
        {
            return Ok(reply::<Value, _>(Err(ContractError::contract_mismatch())));
        }
        let arguments = Value::Object(arguments.unwrap_or_default());
        match self
            .registry
            .prepare(self.identity.surface.clone(), &name, arguments)
        {
            Ok(prepared) => {
                service
                    .call(Call {
                        prepared,
                        context: request_context,
                    })
                    .await
            }
            Err(error) => Ok(reply::<Value, _>(Err(error))),
        }
    }
}

// MCP output schemas describe structured object content. A grouped tool
// advertises one only when every action returns the same object shape.
fn output_schemas(operations: &[Value]) -> BTreeMap<&str, Option<&Value>> {
    let mut outputs = BTreeMap::new();
    for operation in operations {
        let Some(tool) = operation["tool"].as_str() else {
            continue;
        };
        let schema = &operation["outputSchema"];
        let schema = (schema["type"] == "object").then_some(schema);
        outputs
            .entry(tool)
            .and_modify(|shared: &mut Option<&Value>| {
                if *shared != schema {
                    *shared = None;
                }
            })
            .or_insert(schema);
    }
    outputs
}
