use opcon::{
    AuthorizationError, ContractError, Exposure, Surface,
    conformance::{Call, Case, Expected, Failure, INTEGER_TOKENS, Stage},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Lookup {
    tenant: u32,
    sequence: u64,
}

fn public(_: &str, _: &Value) -> Vec<Exposure> {
    vec![
        Exposure::new(Surface::Cli, "events")
            .action("get")
            .rename("id", "sequence")
            .fixed("tenant", json!(7)),
        Exposure::new(Surface::Mcp, "lookup")
            .default("sequence", json!(u64::MAX))
            .fixed("tenant", json!(7)),
    ]
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct LookupError(String);

impl From<ContractError> for LookupError {
    fn from(error: ContractError) -> Self {
        Self(error.code)
    }
}

#[opcon::service(typescript = false)]
trait Events {
    #[operation(exposures = public)]
    fn read(request: Lookup) -> Result<u64, LookupError>;
}

struct Store;
impl EventsSync for Store {
    fn read(&mut self, request: Lookup) -> Result<u64, LookupError> {
        Ok(request.sequence)
    }
}

fn lookup() -> Case {
    Case {
        calls: vec![
            Call {
                surface: Surface::Cli,
                tool: "events".into(),
                arguments: r#"{"action":"get","id":18446744073709551615}"#.into(),
            },
            Call {
                surface: Surface::Mcp,
                tool: "lookup".into(),
                arguments: "{}".into(),
            },
        ],
        expected: Expected::Success {
            operation: "read".into(),
            request: r#"{"sequence":18446744073709551615,"tenant":7}"#.into(),
            output: Some("18446744073709551615".into()),
        },
    }
}

fn failure(stage: Stage, code: &str) -> Failure {
    Failure {
        stage,
        code: code.into(),
    }
}

#[test]
fn shared_fixture_checks_distinct_routes_and_typed_results() {
    let registry = EventsContract::registry();
    let fixture = serde_json::to_value(lookup()).unwrap();
    assert!(fixture["calls"][0]["arguments"].is_string());
    let case: Case = serde_json::from_value(fixture).unwrap();
    case.check(registry).unwrap();
    let mut surfaces = Vec::new();
    case.check_with(registry, |call, prepared| {
        surfaces.push(call.surface.clone());
        let request = EventsContract::decode(prepared).unwrap();
        let response = EventsContract::dispatch_sync(&mut Store, request);
        Ok(EventsContract::into_result(response).unwrap().into())
    })
    .unwrap();
    assert_eq!(surfaces, [Surface::Cli, Surface::Mcp]);
    let error = case
        .check_with(registry, |call, _| match call.surface {
            Surface::Cli => Ok(json!(u64::MAX)),
            _ => Ok(json!(u64::MAX - 1)),
        })
        .unwrap_err();
    assert!(error.contains("Call 1"));
    let error = case
        .check_with(registry, |_, _| Ok(json!("private response")))
        .unwrap_err();
    assert!(!error.contains("private response"));
}

#[test]
fn overrides_and_hidden_routes_never_reach_the_host() {
    let registry = EventsContract::registry();
    let mut case = lookup();
    case.expected = Expected::Failure(failure(Stage::Prepare, "invalid_arguments"));
    case.calls[0].arguments = r#"{"action":"get","id":1,"tenant":7}"#.into();
    case.calls[1].arguments = r#"{"tenant":7}"#.into();
    case.check_with(registry, |_, _| panic!("fixed field override"))
        .unwrap();
    for call in &mut case.calls {
        call.surface = Surface::Rust;
    }
    assert!(case.check(registry).is_err());
    case.expected = Expected::Failure(failure(Stage::Prepare, "unknown_operation"));
    case.check(registry).unwrap();
    let mut case = lookup();
    case.expected = Expected::Failure(failure(Stage::Prepare, "invalid_arguments"));
    assert!(
        case.check_with(registry, |_, _| panic!("unexpected host call"))
            .is_err()
    );
}

#[test]
fn denial_and_invalid_success_are_distinct_observations() {
    let registry = EventsContract::registry();
    let mut case = lookup();
    case.expected = Expected::Failure(failure(Stage::Authorize, "permission_denied"));
    assert!(case.check(registry).is_err());
    case.check_with(registry, |_, prepared| {
        let denied = EventsContract::decode_authorized(prepared, |request| {
            let EventsRequest::Read { request } = request;
            if request.tenant == 7 && request.sequence > 100 {
                return Err("permission_denied");
            }
            Ok(())
        });
        match denied {
            Err(AuthorizationError::Denied(code)) => Err(failure(Stage::Authorize, code)),
            _ => panic!("expected a typed policy denial"),
        }
    })
    .unwrap();
    assert!(
        case.check_with(registry, |_, _| {
            Err(failure(Stage::Dispatch, "permission_denied"))
        })
        .is_err()
    );
    case.expected = Expected::Failure(failure(Stage::Output, "invalid_response"));
    case.check_with(registry, |_, _| Ok(json!(null))).unwrap();
    assert!(case.check_with(registry, |_, _| Ok(json!(12))).is_err());
}

#[test]
fn integer_tokens_survive_nested_json_transport() {
    for token in INTEGER_TOKENS {
        let text = format!(r#"{{"items":[{token}]}}"#);
        let decoded: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded["items"][0].to_string(), *token);
        assert_eq!(serde_json::to_string(&decoded).unwrap(), text);
    }
}
