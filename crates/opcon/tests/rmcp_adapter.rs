//! The rmcp adapter over a real in-process MCP connection.

use opcon::{
    ContractError, Exposure, Surface,
    rmcp::{CONTRACT_META, Call, Host, reply, router},
};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    handler::server::router::tool::ToolRouter,
    model::{
        CallToolRequest, CallToolRequestParams, CallToolResponse, CallToolResult, ClientRequest,
        JsonObject, MetaObject, RequestMetaObject, ServerCapabilities, ServerConfig,
    },
    service::{PeerRequestOptions, RunningService},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::Notify;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Job {
    title: String,
    queue: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Lookup {
    id: u64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Queued {
    id: u64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Failure {
    code: String,
    message: String,
}

impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self {
        Self {
            code: error.code,
            message: error.message,
        }
    }
}

fn public(name: &str, _: &Value) -> Vec<Exposure> {
    let mcp = Exposure::new(Surface::Mcp, name);
    vec![match name {
        "enqueue" => Exposure::new(Surface::Mcp, "add_job")
            .rename("summary", "title")
            .fixed("queue", json!("tutorial")),
        _ => mcp,
    }]
}

#[opcon::service(typescript = false, tarpc = false)]
trait Jobs {
    /// Queue a job. Requires host-granted permission.
    #[operation(exposures = public)]
    fn enqueue(request: Job) -> Result<Queued, Failure>;
    /// Describe a job as text.
    #[operation(exposures = public)]
    fn describe(request: Lookup) -> Result<String, Failure>;
    /// Wait until the client cancels.
    #[operation(exposures = public)]
    fn wait(request: Lookup) -> Result<Queued, Failure>;
}

#[derive(Clone)]
struct Server {
    router: ToolRouter<Self>,
    allow_enqueue: bool,
    cancelled: Arc<Notify>,
}

impl Host for Server {
    async fn call(&self, call: Call) -> Result<CallToolResponse, ErrorData> {
        if call.prepared.operation == "enqueue" && !self.allow_enqueue {
            return Ok(reply::<Value, _>(Err(Failure {
                code: "permission_denied".into(),
                message: "enqueue is not granted".into(),
            })));
        }
        let response = match JobsContract::decode(call.prepared).map_err(Failure::from) {
            Err(error) => return Ok(reply::<Value, _>(Err(error))),
            Ok(JobsRequest::Enqueue { request }) => JobsResponse::Enqueue(Ok(Queued {
                id: request.title.len() as u64,
            })),
            Ok(JobsRequest::Describe { request }) => {
                JobsResponse::Describe(Ok(format!("job {}", request.id)))
            }
            Ok(JobsRequest::Wait { .. }) => {
                call.context.ct.cancelled().await;
                self.cancelled.notify_one();
                JobsResponse::Wait(Err(Failure {
                    code: "cancelled".into(),
                    message: "cancelled".into(),
                }))
            }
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

async fn connect(allow_enqueue: bool) -> (RunningService<rmcp::RoleClient, ()>, Arc<Notify>) {
    let cancelled = Arc::new(Notify::new());
    let server = Server {
        router: router(JobsContract::registry(), Surface::Mcp).unwrap(),
        allow_enqueue,
        cancelled: cancelled.clone(),
    };
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        server
            .serve(tokio::io::split(server_io))
            .await
            .unwrap()
            .waiting()
            .await
    });
    let client = ().serve(tokio::io::split(client_io)).await.unwrap();
    (client, cancelled)
}

fn call(tool: &'static str, arguments: Value) -> CallToolRequestParams {
    let Value::Object(arguments) = arguments else {
        panic!("tool arguments are objects")
    };
    CallToolRequestParams::new(tool).with_arguments(arguments)
}

fn pinned(mut params: CallToolRequestParams, identity: Value) -> CallToolRequestParams {
    params.meta = Some(RequestMetaObject(MetaObject(JsonObject::from_iter([(
        CONTRACT_META.to_owned(),
        identity,
    )]))));
    params
}

fn structured(result: &CallToolResult) -> &Value {
    result.structured_content.as_ref().expect("structured")
}

#[tokio::test(flavor = "current_thread")]
async fn discovery_and_calls_follow_the_registry_and_leave_policy_to_the_host() {
    let (client, _) = connect(false).await;
    let identity = serde_json::to_value(JobsContract::registry().identity(Surface::Mcp)).unwrap();

    let mut tools = client.list_all_tools().await.unwrap();
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    let names: Vec<_> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(names, ["add_job", "describe", "wait"]);
    for tool in &tools {
        assert_eq!(tool.meta.as_ref().unwrap()[CONTRACT_META], identity);
    }
    let add_job = &tools[0];
    assert!(add_job.input_schema["properties"].get("summary").is_some());
    assert!(add_job.input_schema["properties"].get("queue").is_none());
    assert_eq!(add_job.output_schema.as_ref().unwrap()["type"], "object");
    // MCP output schemas describe objects; text results advertise none.
    assert!(tools[1].output_schema.is_none());

    let denied = client
        .call_tool(call("add_job", json!({"summary": "report"})))
        .await
        .unwrap();
    assert_eq!(denied.is_error, Some(true));
    assert_eq!(structured(&denied)["code"], "permission_denied");

    let invalid = client
        .call_tool(call(
            "add_job",
            json!({"summary": "report", "queue": "tutorial"}),
        ))
        .await
        .unwrap();
    assert_eq!(invalid.is_error, Some(true));
    assert_eq!(structured(&invalid)["code"], "invalid_arguments");

    let text = client
        .call_tool(pinned(call("describe", json!({"id": 7})), identity.clone()))
        .await
        .unwrap();
    assert_eq!(text.is_error, Some(false));
    assert!(text.structured_content.is_none());
    assert_eq!(text.content[0].as_text().unwrap().text, "job 7");

    let mut stale = identity.clone();
    stale["fingerprint"] = json!("0");
    let drift = client
        .call_tool(pinned(call("describe", json!({"id": 7})), stale))
        .await
        .unwrap();
    assert_eq!(drift.is_error, Some(true));
    assert_eq!(structured(&drift)["code"], "contract_mismatch");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn granted_calls_return_structured_results_and_cancellation_reaches_the_host() {
    let (client, cancelled) = connect(true).await;
    let queued = client
        .call_tool(call("add_job", json!({"summary": "report"})))
        .await
        .unwrap();
    assert_eq!(queued.is_error, Some(false));
    assert_eq!(structured(&queued), &json!({"id": 6}));

    let notified = cancelled.notified();
    let handle = client
        .send_cancellable_request(
            ClientRequest::CallToolRequest(CallToolRequest::new(call("wait", json!({"id": 1})))),
            PeerRequestOptions::no_options(),
        )
        .await
        .unwrap();
    handle.cancel(None).await.unwrap();
    // One deadline turns a lost cancellation into a failure instead of a hang.
    tokio::time::timeout(Duration::from_secs(5), notified)
        .await
        .expect("the host observed cancellation");
    client.cancel().await.unwrap();
}
