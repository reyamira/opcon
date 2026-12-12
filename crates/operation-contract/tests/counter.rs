//! An independent non-desktop consumer. Calls use tarpc's real generated Serve.
use operation_contract::{ContractError, Exposure, JsonValue, SchemaValidator, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use tarpc::server::Serve;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, TS)]
#[serde(deny_unknown_fields)]
struct Change {
    delta: u64,
    scope: String,
    note: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, TS)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, TS)]
struct State {
    count: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, TS)]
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

#[operation_contract::service(derive = [Clone])]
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
impl CounterApi for &Counter {
    async fn change(
        self,
        _: tarpc::context::Context,
        request: Change,
    ) -> Result<JsonValue, Failure> {
        assert_eq!(request.scope, "private");
        let value = self
            .value
            .get()
            .checked_add(request.delta)
            .ok_or(Failure::Overflow)?;
        self.value.set(value);
        Ok(json!({"count": value}).into())
    }
    async fn reset(self, _: tarpc::context::Context, _: Empty) -> Result<JsonValue, Failure> {
        self.value.set(0);
        Ok(json!({"count": 0}).into())
    }
    async fn snapshot(self, _: tarpc::context::Context, _: Empty) -> Result<State, Failure> {
        Ok(State {
            count: self.value.get(),
        })
    }
}

fn dispatch(
    counter: &Counter,
    surface: Surface,
    tool: &str,
    arguments: Value,
) -> Result<JsonValue, Failure> {
    let request = CounterApiContract::prepare(surface, tool, arguments)?;
    let response =
        futures::executor::block_on(counter.serve().serve(tarpc::context::current(), request))
            .expect("local Serve dispatch");
    CounterApiContract::into_result(response)
}

#[test]
fn generated_handler_changes_state_only_after_valid_exposure() {
    let counter = Counter::default();
    assert_eq!(
        dispatch(&counter, Surface::Mcp, "counter", json!({"action": "add"})).unwrap()["count"],
        1
    );
    for arguments in [
        json!({"action":"add", "scope":"private"}),
        json!({"action":"add", "delta":2}),
        json!({"action":"add", "note":"hidden"}),
        json!({"action":"add", "amount":null}),
        json!({"action":"reset"}),
    ] {
        assert!(dispatch(&counter, Surface::Mcp, "counter", arguments).is_err());
    }
    assert!(dispatch(&counter, Surface::Mcp, "reset", json!({})).is_err());
    assert_eq!(counter.value.get(), 1);
    assert_eq!(
        dispatch(
            &counter,
            Surface::Named("audit".into()),
            "counter",
            json!({"action":"add", "amount":4})
        )
        .unwrap()["count"],
        5
    );
    assert_eq!(
        dispatch(&counter, Surface::Mcp, "snapshot", json!({})).unwrap()["count"],
        5
    );
    dispatch(&counter, Surface::Rust, "reset", json!({})).unwrap();
    assert_eq!(counter.value.get(), 0);
}

#[test]
fn full_width_numbers_survive_real_envelopes_and_type_generation() {
    let counter = Counter::default();
    let arguments: Value =
        serde_json::from_str(r#"{"action":"add","amount":18446744073709551615}"#).unwrap();
    let request = CounterApiContract::prepare(Surface::Javascript, "counter", arguments).unwrap();
    // The additional Clone derive applies to the actual tarpc request envelope.
    let encoded = serde_json::to_string(&request.clone()).unwrap();
    let decoded: CounterApiRequest = serde_json::from_str(&encoded).unwrap();
    let response =
        futures::executor::block_on((&counter).serve().serve(tarpc::context::current(), decoded))
            .unwrap();
    let response_json = serde_json::to_string(&response.clone()).unwrap();
    let response: CounterApiResponse = serde_json::from_str(&response_json).unwrap();
    let value = CounterApiContract::into_result(response).unwrap();
    assert_eq!(value["count"].to_string(), "18446744073709551615");
    let types = CounterApiContract::typescript().unwrap();
    assert!(types.contains("number | bigint"));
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
    let binding = operation_contract::typescript_binding("TreeTuple", &schema).unwrap();
    assert!(binding.contains("TreeTupleRef"));
}
