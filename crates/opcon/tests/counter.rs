//! An independent consumer with shared local, tarpc, and socket contracts.
use opcon::{ContractError, Exposure, JsonValue, SchemaValidator, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
#[cfg(feature = "tarpc")]
use tarpc::server::Serve;
#[cfg(feature = "typescript")]
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "typescript", derive(TS))]
#[serde(deny_unknown_fields)]
struct Change {
    delta: u64,
    scope: String,
    note: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "typescript", derive(TS))]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "typescript", derive(TS))]
struct State {
    count: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "typescript", derive(TS))]
enum Failure {
    Contract { code: String },
    Overflow,
}
impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self {
        Self::Contract { code: error.code }
    }
}

fn projection(_: &str, _: &Value) -> Vec<Exposure> {
    vec![
        Surface::Mcp,
        Surface::Javascript,
        Surface::Named("audit".into()),
    ]
    .into_iter()
    .map(|surface| {
        Exposure::new(surface, "counter")
            .action("add")
            .fixed("scope", json!("private"))
            .rename("amount", "delta")
            .default("amount", json!(1))
            .fields(["amount"])
    })
    .collect()
}
fn rust_only(_: &str, _: &Value) -> Vec<Exposure> {
    vec![Exposure::new(Surface::Rust, "reset")]
}

#[opcon::service(sync, derive = [Clone])]
trait CounterApi {
    /// Add to the private counter without exposing its scope field.
    #[operation(exposures = projection)]
    async fn change(request: Change) -> Result<JsonValue, Failure>;
    #[operation(exposures = rust_only)]
    async fn reset(request: Empty) -> Result<JsonValue, Failure>;
    async fn snapshot(request: Empty) -> Result<State, Failure>;
}

#[derive(Default)]
struct Counter {
    value: Cell<u64>,
}
impl Counter {
    fn change(&self, request: Change) -> Result<JsonValue, Failure> {
        assert_eq!(request.scope, "private");
        let value = self
            .value
            .get()
            .checked_add(request.delta)
            .ok_or(Failure::Overflow)?;
        self.value.set(value);
        Ok(json!({"count": value}).into())
    }
    fn reset(&self, _: Empty) -> Result<JsonValue, Failure> {
        self.value.set(0);
        Ok(json!({"count": 0}).into())
    }
    fn snapshot(&self, _: Empty) -> Result<State, Failure> {
        Ok(State {
            count: self.value.get(),
        })
    }
}
#[cfg(feature = "tarpc")]
impl CounterApi for &Counter {
    async fn change(
        self,
        _: tarpc::context::Context,
        request: Change,
    ) -> Result<JsonValue, Failure> {
        Counter::change(self, request)
    }
    async fn reset(self, _: tarpc::context::Context, request: Empty) -> Result<JsonValue, Failure> {
        Counter::reset(self, request)
    }
    async fn snapshot(self, _: tarpc::context::Context, request: Empty) -> Result<State, Failure> {
        Counter::snapshot(self, request)
    }
}
impl CounterApiSync for Counter {
    fn change(&mut self, request: Change) -> Result<JsonValue, Failure> {
        Counter::change(self, request)
    }
    fn reset(&mut self, request: Empty) -> Result<JsonValue, Failure> {
        Counter::reset(self, request)
    }
    fn snapshot(&mut self, request: Empty) -> Result<State, Failure> {
        Counter::snapshot(self, request)
    }
}

impl CounterApiAsync for Counter {
    async fn change(&mut self, request: Change) -> Result<JsonValue, Failure> {
        Counter::change(self, request)
    }
    async fn reset(&mut self, request: Empty) -> Result<JsonValue, Failure> {
        Counter::reset(self, request)
    }
    async fn snapshot(&mut self, request: Empty) -> Result<State, Failure> {
        Counter::snapshot(self, request)
    }
}

fn dispatch(
    counter: &mut Counter,
    surface: Surface,
    tool: &str,
    arguments: Value,
) -> Result<JsonValue, Failure> {
    let request = CounterApiContract::prepare(surface, tool, arguments)?;
    let response =
        futures::executor::block_on(CounterApiContract::dispatch_async(counter, request));
    CounterApiContract::into_result(response)
}

#[test]
fn generated_handler_changes_state_only_after_valid_exposure() {
    let mut counter = Counter::default();
    assert_eq!(
        dispatch(
            &mut counter,
            Surface::Mcp,
            "counter",
            json!({"action": "add"})
        )
        .unwrap()["count"],
        1
    );
    for arguments in [
        json!({"action":"add", "scope":"private"}),
        json!({"action":"add", "delta":2}),
        json!({"action":"add", "note":"hidden"}),
        json!({"action":"add", "amount":null}),
        json!({"action":"reset"}),
    ] {
        assert!(dispatch(&mut counter, Surface::Mcp, "counter", arguments).is_err());
    }
    assert!(dispatch(&mut counter, Surface::Mcp, "reset", json!({})).is_err());
    assert_eq!(counter.value.get(), 1);
    assert_eq!(
        dispatch(
            &mut counter,
            Surface::Named("audit".into()),
            "counter",
            json!({"action":"add", "amount":4})
        )
        .unwrap()["count"],
        5
    );
    assert_eq!(
        dispatch(&mut counter, Surface::Mcp, "snapshot", json!({})).unwrap()["count"],
        5
    );
    dispatch(&mut counter, Surface::Rust, "reset", json!({})).unwrap();
    assert_eq!(counter.value.get(), 0);
}

#[test]
fn sync_dispatch_retains_state_and_typed_results() {
    let mut counter = Counter::default();
    let handler: &mut dyn CounterApiSync = &mut counter;
    let add = |amount: u64| {
        let args = json!({"action": "add", "amount": amount});
        CounterApiContract::prepare(Surface::Mcp, "counter", args).unwrap()
    };
    let response = CounterApiContract::dispatch_sync(handler, add(4));
    assert_eq!(
        CounterApiContract::into_result(response).unwrap()["count"],
        4
    );
    assert!(matches!(
        CounterApiContract::dispatch_sync(handler, add(u64::MAX)),
        CounterApiResponse::Change(Err(Failure::Overflow))
    ));
    let snapshot = CounterApiRequest::Snapshot { request: Empty {} };
    assert!(matches!(
        CounterApiContract::dispatch_sync(handler, snapshot),
        CounterApiResponse::Snapshot(Ok(State { count: 4 }))
    ));
    let reset = CounterApiRequest::Reset { request: Empty {} };
    let response = CounterApiContract::dispatch_sync(handler, reset);
    assert_eq!(
        CounterApiContract::into_result(response).unwrap()["count"],
        0
    );
    assert_eq!(counter.value.get(), 0);
}

#[cfg(unix)]
#[test]
fn sync_dispatch_roundtrips_over_unix_stream() {
    use std::{net::Shutdown, os::unix::net::UnixStream};

    let (client, server) = UnixStream::pair().unwrap();
    let mut counter = Counter::default();
    let args = json!({"action": "add", "amount": 7});
    let request = CounterApiContract::prepare(Surface::Mcp, "counter", args).unwrap();
    serde_json::to_writer(&client, &request).unwrap();
    client.shutdown(Shutdown::Write).unwrap();

    let request: CounterApiRequest = serde_json::from_reader(&server).unwrap();
    let response = CounterApiContract::dispatch_sync(&mut counter, request);
    serde_json::to_writer(server, &response).unwrap();

    let response: CounterApiResponse = serde_json::from_reader(client).unwrap();
    assert_eq!(
        CounterApiContract::into_result(response).unwrap()["count"],
        7
    );
    assert_eq!(counter.value.get(), 7);
}

#[test]
fn full_width_numbers_survive_real_envelopes_and_type_generation() {
    let mut counter = Counter::default();
    let arguments: Value =
        serde_json::from_str(r#"{"action":"add","amount":18446744073709551615}"#).unwrap();
    let request = CounterApiContract::prepare(Surface::Javascript, "counter", arguments).unwrap();
    // Additional derives apply to the canonical request and response envelopes.
    let encoded = serde_json::to_string(&request.clone()).unwrap();
    let decoded: CounterApiRequest = serde_json::from_str(&encoded).unwrap();
    let response =
        futures::executor::block_on(CounterApiContract::dispatch_async(&mut counter, decoded));
    let response_json = serde_json::to_string(&response.clone()).unwrap();
    let response: CounterApiResponse = serde_json::from_str(&response_json).unwrap();
    let value = CounterApiContract::into_result(response).unwrap();
    assert_eq!(value["count"].to_string(), "18446744073709551615");
    #[cfg(feature = "typescript")]
    {
        let types = CounterApiContract::typescript().unwrap();
        assert!(types.contains("number | bigint"));
    }
    let tools = CounterApiContract::registry().tools(Surface::Mcp);
    let tool = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "counter")
        .unwrap();
    let validator = SchemaValidator::new(&tool["inputSchema"]).unwrap();
    assert!(validator.is_valid(&json!({"action":"add"})));
    assert!(!validator.is_valid(&json!({"action":"add", "scope":"private"})));
    assert!(!validator.is_valid(&json!({"action":"reset"})));
}

#[cfg(feature = "tarpc")]
#[test]
fn tarpc_client_and_direct_stub_share_the_contract_envelopes() {
    use tarpc::RequestName;

    let counter = Counter::default();
    let stub: ServeCounterApi<&Counter> = (&counter).serve();
    fn client(stub: impl CounterApiStub) -> CounterApiClient<impl CounterApiStub> {
        CounterApiClient::from(stub)
    }
    let client = client(stub.clone());
    let request =
        CounterApiContract::prepare(Surface::Mcp, "counter", json!({"action":"add", "amount":4}))
            .unwrap();
    assert_eq!(request.name(), "CounterApi.change");
    let encoded = serde_json::to_value(&request).unwrap();
    let response =
        futures::executor::block_on(stub.serve(tarpc::context::current(), request)).unwrap();
    assert_eq!(
        CounterApiContract::into_result(response).unwrap()["count"],
        4
    );
    let snapshot =
        futures::executor::block_on(client.snapshot(tarpc::context::current(), Empty {}))
            .unwrap()
            .unwrap();
    assert_eq!(snapshot.count, 4);
    assert!(matches!(
        futures::executor::block_on(client.change(
            tarpc::context::current(),
            Change {
                delta: u64::MAX,
                scope: "private".into(),
                note: None,
            }
        ))
        .unwrap(),
        Err(Failure::Overflow)
    ));
    assert_eq!(counter.value.get(), 4);

    let mut local = Counter::default();
    let request = serde_json::from_value(encoded).unwrap();
    let response = CounterApiContract::dispatch_sync(&mut local, request);
    assert_eq!(
        CounterApiContract::into_result(response).unwrap()["count"],
        snapshot.count
    );
}

#[test]
fn offline_schema_enforces_recursion_tuples_patterns_and_unused_references() {
    let schema = json!({
        "$defs": {"node": {"type":"object", "properties": {
            "name": {"type":"string", "pattern":"^[A-Z]+$"},
            "children": {"type":"array", "items":{"$ref":"#/$defs/node"}}
        }, "required":["name"], "additionalProperties":false}},
        "type":"array", "prefixItems":[{"$ref":"#/$defs/node"},{"type":"integer", "minimum":0}],
        "items":false, "minItems":2
    });
    let validator = SchemaValidator::new(&schema).unwrap();
    assert!(validator.is_valid(&json!([{"name":"ROOT", "children":[{"name":"LEAF"}]}, 3])));
    for invalid in [
        json!([{"name":"bad"},3]),
        json!([{"name":"ROOT","children":[{"name":"bad"}]},3]),
        json!([{"name":"ROOT"},-1]),
        json!([{"name":"ROOT"},1,2]),
    ] {
        assert!(!validator.is_valid(&invalid));
    }
    assert!(SchemaValidator::new(&json!({"$defs":{"unused":{"$ref":"#/$defs/missing"}}})).is_err());
    assert!(SchemaValidator::new(&json!({"$ref":"https://example.invalid/schema"})).is_err());
    assert!(SchemaValidator::new(&json!({"type":"string","pattern":"["})).is_err());
    // Arbitrary instance metadata is not mistaken for a schema reference.
    assert!(
        SchemaValidator::new(&json!({"const":{"$ref":"literal instance data"}}))
            .unwrap()
            .is_valid(&json!({"$ref":"literal instance data"}))
    );
    #[cfg(feature = "typescript")]
    {
        let binding = opcon::typescript_binding("TreeTuple", &schema).unwrap();
        assert!(binding.contains("TreeTupleRef"));
    }
}
