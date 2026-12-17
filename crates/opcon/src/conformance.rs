//! Portable test cases for equivalent calls on different interfaces.
//!
//! Payloads are JSON text inside the fixture. Loading it in JavaScript cannot
//! round integer tokens before the codec sees them. Use synthetic data:
//! expected canonical requests can contain hidden bindings.
//!
//! [`Case::check`] tests the registry without a handler. [`Case::check_with`]
//! also runs the host's adapter and checks each returned success or failure.
//! Neither method starts a server or supplies permissions.

use crate::{PreparedCall, Registry, Surface};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Integer tokens for both directions of a lossless JSON codec test.
pub const INTEGER_TOKENS: &[&str] = &[
    "9007199254740991",
    "9007199254740992",
    "9007199254740993",
    "-9223372036854775808",
    "18446744073709551615",
];

/// One public spelling. Grouped tools include `action` in `arguments`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub surface: Surface,
    pub tool: String,
    /// JSON text, before projection.
    pub arguments: String,
}

/// A failure at the wrong stage is a mismatch even if its code is correct.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Prepare,
    Decode,
    Authorize,
    Dispatch,
    Output,
}

/// The public code, without host diagnostics or payloads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub stage: Stage,
    pub code: String,
}

/// The common outcome of all public spellings in a case.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Expected {
    Success {
        operation: String,
        /// Canonical JSON text after projection, before typed deserialization.
        request: String,
        /// Optional successful payload as JSON text. `"null"` checks JSON null.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
    },
    Failure(Failure),
}

/// One expectation shared by one or more public calls, in fixture order.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub calls: Vec<Call>,
    pub expected: Expected,
}

type Host<'a> = dyn FnMut(&Call, PreparedCall) -> Result<Value, Failure> + 'a;

impl Case {
    /// Check projection, preparation failures, and the schema of any example
    /// output. This cannot establish that a handler returns the example.
    pub fn check(&self, registry: &Registry) -> Result<(), String> {
        self.run(registry, None)
    }

    /// Invoke the host only after preparation. Return the unwrapped success
    /// payload or the observed failure stage and public code. All successes
    /// must satisfy the declared output schema, even without an exact example.
    /// Use an isolated host per call when testing mutations.
    pub fn check_with(
        &self,
        registry: &Registry,
        mut invoke: impl FnMut(&Call, PreparedCall) -> Result<Value, Failure>,
    ) -> Result<(), String> {
        self.run(registry, Some(&mut invoke))
    }

    fn run(&self, registry: &Registry, mut host: Option<&mut Host<'_>>) -> Result<(), String> {
        if self.calls.is_empty() {
            return Err("A case needs at least one call.".into());
        }
        let expected = match &self.expected {
            Expected::Success {
                operation,
                request,
                output,
            } => {
                let request = serde_json::from_str::<Value>(request)
                    .map_err(|_| "Invalid canonical request JSON.")?;
                let output = output
                    .as_deref()
                    .map(serde_json::from_str::<Value>)
                    .transpose()
                    .map_err(|_| "Invalid expected output JSON.")?;
                if let Some(value) = &output {
                    registry
                        .validate_output(operation, value)
                        .map_err(|_| "Expected output violates the operation schema.")?;
                }
                Ok((operation.as_str(), request, output))
            }
            Expected::Failure(failure) => Err(failure),
        };
        for (index, call) in self.calls.iter().enumerate() {
            let mismatch = |reason: &str| format!("Call {index}: {reason}");
            let arguments = serde_json::from_str(&call.arguments)
                .map_err(|_| mismatch("invalid argument JSON"))?;
            let prepared = registry.prepare(call.surface.clone(), &call.tool, arguments);
            match (&expected, prepared) {
                (Ok(_), Err(_)) => return Err(mismatch("unexpected preparation failure")),
                (Ok((operation, request, output)), Ok(prepared)) => {
                    if prepared.operation != *operation || prepared.request != *request {
                        return Err(mismatch("canonical operation or arguments differ"));
                    }
                    if let Some(invoke) = &mut host {
                        let value = invoke(call, prepared)
                            .map_err(|_| mismatch("unexpected host failure"))?;
                        registry
                            .validate_output(operation, &value)
                            .map_err(|_| mismatch("invalid successful output"))?;
                        if output.as_ref().is_some_and(|expected| *expected != value) {
                            return Err(mismatch("successful output differs"));
                        }
                    }
                }
                (Err(failure), Err(error)) => {
                    if failure.stage != Stage::Prepare || failure.code != error.code {
                        return Err(mismatch("preparation failure stage or code differs"));
                    }
                }
                (Err(failure), Ok(prepared)) => failure
                    .check_host(registry, call, prepared, host.as_deref_mut())
                    .map_err(mismatch)?,
            }
        }
        Ok(())
    }
}

impl Failure {
    fn check_host(
        &self,
        registry: &Registry,
        call: &Call,
        prepared: PreparedCall,
        host: Option<&mut Host<'_>>,
    ) -> Result<(), &'static str> {
        if self.stage == Stage::Prepare {
            return Err("expected rejection before host invocation");
        }
        let invoke = host.ok_or("a host failure requires check_with")?;
        // Only an output failure needs the name after the host consumes the call.
        let operation = (self.stage == Stage::Output).then(|| prepared.operation.clone());
        let actual = match invoke(call, prepared) {
            Err(failure) => failure,
            Ok(value) => {
                let error = operation
                    .and_then(|name| registry.validate_output(&name, &value).err())
                    .ok_or("expected failure, got success")?;
                Failure {
                    stage: Stage::Output,
                    code: error.code,
                }
            }
        };
        if actual != *self {
            return Err("host failure stage or code differs");
        }
        Ok(())
    }
}
