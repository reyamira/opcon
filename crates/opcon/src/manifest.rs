use crate::{CONTRACT_VERSION, Registry, Surface};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a client pins before mutations: the manifest semantics version, the
/// surface, and that surface's fingerprint. It detects drift, not authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractIdentity {
    pub version: u32,
    pub surface: Surface,
    pub fingerprint: String,
}

/// Portable discovery document for one surface.
///
/// The JSON is flat, so a stored manifest also deserializes as a
/// [`ContractIdentity`]. Readers need neither the Rust service nor OpCon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub surface: Surface,
    pub fingerprint: String,
    /// Grouped tool definitions, as returned by [`Registry::tools`].
    pub tools: Vec<Value>,
    /// Individual projected operations, as returned by [`Registry::operations`].
    pub operations: Vec<Value>,
}

impl Manifest {
    pub fn identity(&self) -> ContractIdentity {
        ContractIdentity {
            version: self.version,
            surface: self.surface.clone(),
            fingerprint: self.fingerprint.clone(),
        }
    }
}

impl Registry {
    pub fn identity(&self, surface: Surface) -> ContractIdentity {
        ContractIdentity {
            version: CONTRACT_VERSION,
            fingerprint: self.fingerprint(surface.clone()),
            surface,
        }
    }

    pub fn manifest(&self, surface: Surface) -> Manifest {
        Manifest {
            version: CONTRACT_VERSION,
            fingerprint: self.fingerprint(surface.clone()),
            tools: self.tool_definitions(&surface),
            operations: self.operation_metadata(&surface),
            surface,
        }
    }
}
