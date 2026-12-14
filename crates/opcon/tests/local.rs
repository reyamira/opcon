//! Local contracts need neither tarpc dispatch nor TypeScript DTO derives.
use opcon::{ContractError, Exposure, Surface};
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
