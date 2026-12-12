#![doc = include_str!("../README.md")]

//! Pure operation metadata and offline validation for generated tarpc services.
//!
//! A registry is immutable after construction. It owns its compiled validators;
//! preparing a call neither compiles schemas nor starts services. Exposure is a
//! discovery and input contract, not runtime authorization.

/// Clap command generation and parsing, available with the `clap` feature.
#[cfg(feature = "clap")]
pub mod clap;

mod registry;
mod schema;
mod typescript;

pub use operation_contract_macros::service;
pub use registry::{Exposure, Operation, PreparedCall, Registry, Surface};
pub use schema::SchemaValidator;
pub use typescript::{TYPESCRIPT_JSON_VALUE, TypeScript, typescript_binding};

// These paths are also used by the outer macro. tarpc's own expansion requires
// the consumer's conventional `tarpc`, `serde`, `schemars`, and `ts_rs` names.
pub use {schemars, serde, serde_json, tarpc, ts_rs};

use serde::{Deserialize, Serialize};
use std::fmt;

/// An open JSON contract. Numbers retain their original JSON precision.
///
/// JavaScript clients must use a lossless JSON codec. JSON.parse cannot preserve
/// integer identifiers outside Number's safe range. This wrapper does not turn
/// JSON numbers into strings or impose a closed shape on application data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JsonValue(pub serde_json::Value);

impl From<serde_json::Value> for JsonValue {
    fn from(value: serde_json::Value) -> Self {
        Self(value)
    }
}

impl From<JsonValue> for serde_json::Value {
    fn from(value: JsonValue) -> Self {
        value.0
    }
}

impl std::ops::Deref for JsonValue {
    type Target = serde_json::Value;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl schemars::JsonSchema for JsonValue {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "JsonValue".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::Schema::from(true)
    }
}

impl ts_rs::TS for JsonValue {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;
    const IS_OPTION: bool = false;
    fn name(_: &ts_rs::Config) -> String {
        "JsonValue".into()
    }
    fn inline(cfg: &ts_rs::Config) -> String {
        Self::name(cfg)
    }
}

/// Sanitized errors never include submitted values, schema literals, or Serde
/// error text. Applications can safely put these diagnostics in public errors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractError {
    pub code: String,
    pub message: String,
}

impl ContractError {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn invalid_arguments() -> Self {
        Self::new(
            "invalid_arguments",
            "Arguments do not satisfy the operation contract.",
        )
    }

    pub fn invalid_definition() -> Self {
        Self::new(
            "invalid_definition",
            "The operation contract definition is invalid.",
        )
    }

    pub fn invalid_response() -> Self {
        Self::new(
            "invalid_response",
            "The response cannot be represented by the wire contract.",
        )
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ContractError {}

/// Draft 2020-12 input schema, with nested references retained when recursive.
pub fn input_schema<T: schemars::JsonSchema>() -> serde_json::Value {
    let mut settings = schemars::generate::SchemaSettings::draft2020_12();
    settings.inline_subschemas = true;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Output schemas describe actual serialization, not accepted input defaults.
pub fn output_schema<T: schemars::JsonSchema>() -> serde_json::Value {
    let mut settings = schemars::generate::SchemaSettings::draft2020_12().for_serialize();
    settings.inline_subschemas = true;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Incremented when generated manifest semantics or the lossless wire contract changes.
pub const CONTRACT_VERSION: u32 = 1;
