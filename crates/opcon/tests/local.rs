//! Local contracts need neither tarpc dispatch nor TypeScript DTO derives.
use opcon::{AuthorizationError, ContractError, Exposure, Surface};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Adjustment {
    delta: u64,
    scope: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Empty {}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Balance {
    count: u64,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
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
    Surface::standard()
        .into_iter()
        .map(|surface| {
            Exposure::new(surface, "ledger")
                .action("adjust")
                .rename("amount", "delta")
                .fixed("scope", json!("private"))
                .fields(["amount"])
        })
        .collect()
}

#[opcon::service(typescript = false)]
trait PlainLedger {
    #[operation(exposures = projection)]
    fn adjust(request: Adjustment) -> Result<Balance, Failure>;
    fn snapshot(request: Empty) -> Result<Balance, Failure>;
}
#[opcon::service(typescript = false)]
trait AsyncLedger {
    #[operation(exposures = projection)]
    async fn adjust(request: Adjustment) -> Result<Balance, Failure>;
    async fn snapshot(request: Empty) -> Result<Balance, Failure>;
}
#[opcon::service(typescript = false)]
trait MixedLedger {
    #[operation(exposures = projection)]
    async fn adjust(request: Adjustment) -> Result<Balance, Failure>;
    fn snapshot(request: Empty) -> Result<Balance, Failure>;
}

#[derive(Default)]
struct Ledger {
    count: u64,
}
impl PlainLedgerSync for Ledger {
    fn adjust(&mut self, request: Adjustment) -> Result<Balance, Failure> {
        assert_eq!(request.scope, "private");
        self.count = self
            .count
            .checked_add(request.delta)
            .ok_or(Failure::Overflow)?;
        PlainLedgerSync::snapshot(self, Empty {})
    }
    fn snapshot(&mut self, _: Empty) -> Result<Balance, Failure> {
        Ok(Balance { count: self.count })
    }
}
impl AsyncLedgerAsync for Ledger {
    async fn adjust(&mut self, request: Adjustment) -> Result<Balance, Failure> {
        PlainLedgerSync::adjust(self, request)
    }
    async fn snapshot(&mut self, request: Empty) -> Result<Balance, Failure> {
        PlainLedgerSync::snapshot(self, request)
    }
}
impl MixedLedgerAsync for Ledger {
    async fn adjust(&mut self, request: Adjustment) -> Result<Balance, Failure> {
        PlainLedgerSync::adjust(self, request)
    }
    fn snapshot(&mut self, request: Empty) -> Result<Balance, Failure> {
        PlainLedgerSync::snapshot(self, request)
    }
}

#[test]
fn local_dispatch_modes_exchange_typed_requests_and_results() {
    use futures::executor::block_on;

    let mut ledger = Ledger::default();
    let args = json!({"action":"adjust", "amount":4});
    let request = PlainLedgerContract::prepare(Surface::Mcp, "ledger", args).unwrap();
    let wire = serde_json::to_value(&request).unwrap();
    assert_eq!(
        wire,
        json!({"Adjust":{"request":{"delta":4,"scope":"private"}}})
    );
    let response = PlainLedgerContract::dispatch_sync(&mut ledger, request);
    assert!(matches!(
        response,
        PlainLedgerResponse::Adjust(Ok(Balance { count: 4 }))
    ));
    assert_eq!(
        serde_json::to_value(response).unwrap(),
        json!({"Adjust":{"Ok":{"count":4}}})
    );

    let request = serde_json::from_value(wire).unwrap();
    let response = block_on(AsyncLedgerContract::dispatch_async(&mut ledger, request));
    assert!(matches!(
        response,
        AsyncLedgerResponse::Adjust(Ok(Balance { count: 8 }))
    ));

    let args = json!({"action":"adjust", "amount":u64::MAX});
    let request = MixedLedgerContract::prepare(Surface::Mcp, "ledger", args).unwrap();
    let response = block_on(MixedLedgerContract::dispatch_async(&mut ledger, request));
    assert_eq!(
        serde_json::to_value(response).unwrap(),
        json!({"Adjust":{"Err":"Overflow"}})
    );

    let request = MixedLedgerContract::prepare(Surface::Rust, "snapshot", json!({})).unwrap();
    let response = block_on(MixedLedgerContract::dispatch_async(&mut ledger, request));
    let wire = serde_json::to_value(response).unwrap();
    assert!(matches!(
        serde_json::from_value(wire).unwrap(),
        PlainLedgerResponse::Snapshot(Ok(Balance { count: 8 }))
    ));
}

#[test]
fn dispatch_modes_share_exposure_validation_and_fingerprints() {
    let plain = PlainLedgerContract::registry();
    let asynchronous = AsyncLedgerContract::registry();
    let mixed = MixedLedgerContract::registry();
    for surface in Surface::standard() {
        for other in [asynchronous, mixed] {
            assert_eq!(plain.tools(surface.clone()), other.tools(surface.clone()));
            assert_eq!(
                plain.operations(surface.clone()),
                other.operations(surface.clone())
            );
            assert_eq!(
                plain.fingerprint(surface.clone()),
                other.fingerprint(surface.clone())
            );
        }
        for registry in [plain, asynchronous, mixed] {
            let attempted = json!({"action":"adjust", "amount":1, "scope":"public"});
            assert!(
                registry
                    .prepare(surface.clone(), "ledger", attempted)
                    .is_err()
            );
        }
    }
}

#[test]
fn authorization_receives_typed_canonical_requests_without_dispatching() {
    let mut ledger = Ledger::default();
    let mut policy_calls = 0;
    let expected_scope = String::from("private");
    let request = PlainLedgerContract::prepare_authorized(
        Surface::Mcp,
        "ledger",
        json!({"action":"adjust", "amount":4}),
        |request| {
            policy_calls += 1;
            assert_eq!(PlainLedgerContract::operation_name(request), "adjust");
            let PlainLedgerRequest::Adjust { request } = request else {
                panic!("expected the canonical adjustment");
            };
            assert_eq!(request.delta, 4);
            assert_eq!(request.scope, expected_scope);
            drop(expected_scope);
            Ok::<(), ()>(())
        },
    )
    .unwrap();
    assert_eq!(policy_calls, 1);
    assert_eq!(PlainLedgerContract::operation_name(&request), "adjust");
    assert_eq!(ledger.count, 0);
    assert!(matches!(
        PlainLedgerContract::dispatch_sync(&mut ledger, request),
        PlainLedgerResponse::Adjust(Ok(Balance { count: 4 }))
    ));

    let prepared = PlainLedgerContract::registry()
        .prepare(Surface::Rust, "snapshot", json!({}))
        .unwrap();
    let request = PlainLedgerContract::decode_authorized(prepared, |request| {
        policy_calls += 1;
        assert_eq!(PlainLedgerContract::operation_name(request), "snapshot");
        assert!(matches!(
            request,
            PlainLedgerRequest::Snapshot { request: Empty {} }
        ));
        Ok::<(), ()>(())
    })
    .unwrap();
    assert_eq!(policy_calls, 2);
    assert_eq!(PlainLedgerContract::operation_name(&request), "snapshot");
    assert_eq!(ledger.count, 4);
}

#[test]
fn authorization_denial_preserves_host_errors_and_prevents_handler_effects() {
    // A host error needs no Debug, Display, Error, serialization, or 'static bound.
    struct HostDenial<'a> {
        reason: &'a str,
    }

    let reason = String::from("this ledger is read-only");
    let mut ledger = Ledger::default();
    let mut policy_calls = 0;
    let mut deny = |request: &PlainLedgerRequest| {
        policy_calls += 1;
        assert_eq!(PlainLedgerContract::operation_name(request), "adjust");
        Err(HostDenial { reason: &reason })
    };
    let denied = PlainLedgerContract::prepare_authorized(
        Surface::Mcp,
        "ledger",
        json!({"action":"adjust", "amount":4}),
        &mut deny,
    )
    .map(|request| PlainLedgerContract::dispatch_sync(&mut ledger, request));
    match denied {
        Err(AuthorizationError::Denied(error)) => assert_eq!(error.reason, reason),
        _ => panic!("expected the host denial"),
    }
    assert_eq!(ledger.count, 0);

    let prepared = PlainLedgerContract::registry()
        .prepare(
            Surface::Mcp,
            "ledger",
            json!({"action":"adjust", "amount":4}),
        )
        .unwrap();
    let denied = PlainLedgerContract::decode_authorized(prepared, deny)
        .map(|request| PlainLedgerContract::dispatch_sync(&mut ledger, request));
    match denied {
        Err(AuthorizationError::Denied(error)) => assert_eq!(error.reason, reason),
        _ => panic!("expected the host denial"),
    }
    assert_eq!(policy_calls, 2);
    assert_eq!(ledger.count, 0);
}

#[test]
fn authorization_skips_policy_for_invalid_arguments_and_forged_prepared_calls() {
    let mut policy_calls = 0;
    for (tool, arguments) in [
        ("missing", json!({})),
        ("ledger", json!({"action":"missing", "amount":1})),
        ("ledger", json!({"action":"adjust", "amount":"invalid"})),
        (
            "ledger",
            json!({"action":"adjust", "amount":1, "scope":"public"}),
        ),
    ] {
        let result = PlainLedgerContract::prepare_authorized(Surface::Mcp, tool, arguments, |_| {
            policy_calls += 1;
            Ok::<(), ()>(())
        });
        assert!(matches!(result, Err(AuthorizationError::Contract(_))));
    }

    let prepared = PlainLedgerContract::registry()
        .prepare(
            Surface::Mcp,
            "ledger",
            json!({"action":"adjust", "amount":1}),
        )
        .unwrap();
    let mut unknown_operation = prepared.clone();
    unknown_operation.operation = "missing".into();
    let mut mismatched_variant = prepared.clone();
    mismatched_variant.variant = "Snapshot".into();
    let mut invalid_request = prepared.clone();
    invalid_request.request["delta"] = json!("invalid");
    let mut unknown_field = prepared;
    unknown_field.request["extra"] = json!(true);
    for prepared in [
        unknown_operation,
        mismatched_variant,
        invalid_request,
        unknown_field,
    ] {
        let result = PlainLedgerContract::decode_authorized(prepared, |_| {
            policy_calls += 1;
            Ok::<(), ()>(())
        });
        assert!(matches!(result, Err(AuthorizationError::Contract(_))));
    }
    assert_eq!(policy_calls, 0);
}
