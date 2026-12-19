mod views;

pub use views::{OperationRef, ToolRef};

use crate::{ContractError, SchemaValidator};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Interface selection does not grant authority to perform an operation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    Rust,
    Repl,
    Mcp,
    Javascript,
    Cli,
    Named(String),
}

impl Surface {
    pub fn standard() -> [Self; 4] {
        [Self::Rust, Self::Repl, Self::Mcp, Self::Javascript]
    }
}

/// One externally callable projection of an operation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exposure {
    pub surface: Surface,
    pub tool: String,
    pub action: Option<String>,
    pub fixed: BTreeMap<String, Value>,
    /// External field name to canonical field name.
    pub renamed: BTreeMap<String, String>,
    /// Defaults use external names and apply only to omitted fields.
    pub defaults: BTreeMap<String, Value>,
    pub fields: Option<BTreeSet<String>>,
}

impl Exposure {
    pub fn new(surface: Surface, tool: impl Into<String>) -> Self {
        Self {
            surface,
            tool: tool.into(),
            action: None,
            fixed: BTreeMap::new(),
            renamed: BTreeMap::new(),
            defaults: BTreeMap::new(),
            fields: None,
        }
    }
    pub fn action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }
    pub fn fixed(mut self, field: impl Into<String>, value: Value) -> Self {
        self.fixed.insert(field.into(), value);
        self
    }
    pub fn rename(mut self, external: impl Into<String>, canonical: impl Into<String>) -> Self {
        self.renamed.insert(external.into(), canonical.into());
        self
    }
    pub fn default(mut self, field: impl Into<String>, value: Value) -> Self {
        self.defaults.insert(field.into(), value);
        self
    }
    pub fn fields(mut self, fields: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.fields = Some(fields.into_iter().map(Into::into).collect());
        self
    }
}

/// Canonical metadata comes from the declared service, not a transport catalog.
pub struct Operation {
    pub name: String,
    pub variant: String,
    pub definition: Value,
    pub output_schema: Value,
    pub exposures: Vec<Exposure>,
}

impl Operation {
    pub fn new(
        name: impl Into<String>,
        variant: impl Into<String>,
        definition: Value,
        output_schema: Value,
        exposures: Vec<Exposure>,
    ) -> Self {
        Self {
            name: name.into(),
            variant: variant.into(),
            definition,
            output_schema,
            exposures,
        }
    }
}

/// Canonical, validated data awaiting generated request decoding.
///
/// Decode validates the canonical shape again before constructing the real
/// generated request. Surface exposure checks belong to `prepare`.
#[derive(Clone, Debug)]
pub struct PreparedCall {
    pub operation: String,
    pub variant: String,
    pub request: Value,
}

struct Canonical {
    operation: Operation,
    validator: Arc<SchemaValidator>,
    output_validator: Arc<SchemaValidator>,
}

struct Projection {
    operation: usize,
    exposure: Exposure,
    schema: Value,
    validator: Option<Arc<SchemaValidator>>,
    forbidden: BTreeSet<String>,
    description: String,
    metadata: Value,
}

#[derive(Default)]
struct Tool {
    flat: Option<usize>,
    actions: BTreeMap<String, usize>,
    description: String,
    input_schema: Value,
    annotations: Map<String, Value>,
}

impl Tool {
    fn indices(&self) -> impl Iterator<Item = usize> {
        self.flat.into_iter().chain(self.actions.values().copied())
    }
}

/// Immutable compiled contracts. Construction fails before a call can dispatch.
pub struct Registry {
    canonical: Vec<Canonical>,
    names: BTreeMap<String, usize>,
    projections: Vec<Projection>,
    tools: BTreeMap<Surface, BTreeMap<String, Tool>>,
    fingerprints: BTreeMap<Surface, String>,
}

impl Registry {
    pub fn new(operations: Vec<Operation>) -> Result<Self, ContractError> {
        let mut registry = Self {
            canonical: Vec::new(),
            names: BTreeMap::new(),
            projections: Vec::new(),
            tools: BTreeMap::new(),
            fingerprints: BTreeMap::new(),
        };
        let mut variants = BTreeSet::new();
        let mut validators = ValidatorCache::default();
        for operation in operations {
            if !valid_name(&operation.name)
                || !valid_name(&operation.variant)
                || registry.names.contains_key(&operation.name)
                || !variants.insert(operation.variant.clone())
            {
                return Err(ContractError::invalid_definition());
            }
            let definition = operation
                .definition
                .as_object()
                .ok_or_else(ContractError::invalid_definition)?;
            if definition.get("name").and_then(Value::as_str) != Some(&operation.name) {
                return Err(ContractError::invalid_definition());
            }
            if let Some(value) = definition.get("description")
                && !value.is_string()
            {
                return Err(ContractError::invalid_definition());
            }
            if let Some(value) = definition.get("readOnly")
                && !value.is_boolean()
            {
                return Err(ContractError::invalid_definition());
            }
            if let Some(value) = definition.get("toolDescription")
                && !value.is_string()
            {
                return Err(ContractError::invalid_definition());
            }
            let schema = definition
                .get("inputSchema")
                .ok_or_else(ContractError::invalid_definition)?;
            let validator = validators.get(schema).map_err(|error| {
                definition_context(error, &operation.name, "canonical input schema")
            })?;
            let output_validator = validators.get(&operation.output_schema).map_err(|error| {
                definition_context(error, &operation.name, "successful output schema")
            })?;
            if let Some(actions) = definition.get("actionDefinitions") {
                for action in actions
                    .as_object()
                    .ok_or_else(ContractError::invalid_definition)?
                    .values()
                {
                    validators
                        .get(
                            action
                                .get("inputSchema")
                                .ok_or_else(ContractError::invalid_definition)?,
                        )
                        .map_err(|error| {
                            definition_context(error, &operation.name, "action input schema")
                        })?;
                }
            }
            let index = registry.canonical.len();
            for exposure in &operation.exposures {
                let projection =
                    Projection::new(index, &operation, exposure.clone(), &mut validators)
                        .map_err(|error| definition_context(error, &operation.name, "exposure"))?;
                let projection_index = registry.projections.len();
                let tool = registry
                    .tools
                    .entry(exposure.surface.clone())
                    .or_default()
                    .entry(exposure.tool.clone())
                    .or_default();
                if let Some(action) = &exposure.action {
                    if tool.flat.is_some()
                        || tool
                            .actions
                            .insert(action.clone(), projection_index)
                            .is_some()
                    {
                        return Err(ContractError::invalid_definition());
                    }
                } else {
                    if tool.flat.replace(projection_index).is_some() || !tool.actions.is_empty() {
                        return Err(ContractError::invalid_definition());
                    }
                }
                registry.projections.push(projection);
            }
            registry.names.insert(operation.name.clone(), index);
            registry.canonical.push(Canonical {
                operation,
                validator,
                output_validator,
            });
        }
        registry.build_tools(&mut validators)?;
        for surface in registry.tools.keys().cloned().collect::<Vec<_>>() {
            let internal: Vec<_> = registry.projections.iter().filter(|p| p.exposure.surface == surface).map(|p| {
                let operation = &registry.canonical[p.operation].operation;
                json!({"metadata": registry.metadata(p), "exposure": p.exposure, "canonical": operation.definition})
            }).collect();
            let bytes = serde_json::to_vec(&sorted(json!({"version": 1, "operations": internal})))
                .map_err(|_| ContractError::invalid_definition())?;
            registry
                .fingerprints
                .insert(surface, format!("{:x}", Sha256::digest(bytes)));
        }
        Ok(registry)
    }

    pub fn definition(&self, operation: &str) -> Option<&Value> {
        self.names
            .get(operation)
            .map(|index| &self.canonical[*index].operation.definition)
    }

    /// Validate a canonical request with the cached validator, without selecting a surface.
    /// This checks data bounds; it grants no runtime authority or interface exposure.
    pub fn validate_canonical(
        &self,
        operation: &str,
        request: &Value,
    ) -> Result<(), ContractError> {
        let index = self
            .names
            .get(operation)
            .ok_or_else(ContractError::invalid_arguments)?;
        self.canonical[*index].validator.validate(request)
    }

    /// Validate a successful output by canonical operation name with its cached validator.
    ///
    /// Tool names and aliases are not accepted. Invalid outputs and unknown names
    /// return a sanitized `ContractError::invalid_response()` without output details.
    pub fn validate_output(&self, operation: &str, value: &Value) -> Result<(), ContractError> {
        let index = self
            .names
            .get(operation)
            .ok_or_else(ContractError::invalid_response)?;
        if self.canonical[*index].output_validator.is_valid(value) {
            Ok(())
        } else {
            Err(ContractError::invalid_response())
        }
    }

    /// Grouped MCP-shaped tool definitions, including the action selector.
    pub fn tools(&self, surface: Surface) -> Value {
        Value::Array(self.tool_definitions(&surface))
    }

    /// Public projected metadata. Fixed fields do not reappear in input schemas.
    pub fn operations(&self, surface: Surface) -> Value {
        Value::Array(self.operation_metadata(&surface))
    }

    pub fn fingerprint(&self, surface: Surface) -> String {
        self.fingerprints
            .get(&surface)
            .cloned()
            .unwrap_or_else(|| format!("{:x}", Sha256::digest(b"operation-contract-v1-empty")))
    }

    pub(crate) fn tool_definitions(&self, surface: &Surface) -> Vec<Value> {
        self.iter_tools(surface)
            .map(|tool| {
                json!({
                    "name": tool.name(),
                    "description": tool.description(),
                    "inputSchema": tool.input_schema(),
                    "annotations": tool.annotations(),
                })
            })
            .collect()
    }

    pub(crate) fn operation_metadata(&self, surface: &Surface) -> Vec<Value> {
        self.projections
            .iter()
            .filter(|p| &p.exposure.surface == surface)
            .map(|p| self.metadata(p))
            .collect()
    }

    pub fn prepare(
        &self,
        surface: Surface,
        tool: &str,
        arguments: Value,
    ) -> Result<PreparedCall, ContractError> {
        self.tool(&surface, tool)
            .ok_or_else(|| {
                ContractError::new(
                    "unknown_operation",
                    "The operation is not exposed on this surface.",
                )
            })?
            .prepare(arguments)
    }

    fn prepare_tool(&self, tool: &Tool, arguments: Value) -> Result<PreparedCall, ContractError> {
        let mut arguments = arguments;
        let object = arguments
            .as_object_mut()
            .ok_or_else(ContractError::invalid_arguments)?;
        let index = if let Some(flat) = tool.flat {
            flat
        } else {
            let action = object
                .remove("action")
                .ok_or_else(ContractError::invalid_arguments)?;
            *tool
                .actions
                .get(
                    action
                        .as_str()
                        .ok_or_else(ContractError::invalid_arguments)?,
                )
                .ok_or_else(|| {
                    ContractError::new(
                        "unknown_action",
                        "The action is not exposed on this surface.",
                    )
                })?
        };
        let projection = &self.projections[index];
        if object.keys().any(|key| {
            projection.forbidden.contains(key)
                || projection
                    .exposure
                    .fields
                    .as_ref()
                    .is_some_and(|fields| !fields.contains(key))
        }) {
            return Err(ContractError::invalid_arguments());
        }
        if let Some(validator) = &projection.validator {
            validator.validate(&arguments)?;
        }
        let object = arguments.as_object_mut().expect("validated object");
        for (key, value) in &projection.exposure.defaults {
            if !object.contains_key(key) {
                object.insert(key.clone(), value.clone());
            }
        }
        // Taking each external key prevents order-dependent rename chains.
        let mut renamed = Map::new();
        for (external, canonical) in &projection.exposure.renamed {
            if let Some(value) = object.remove(external) {
                renamed.insert(canonical.clone(), value);
            }
        }
        object.append(&mut renamed);
        for (key, value) in &projection.exposure.fixed {
            object.insert(key.clone(), value.clone());
        }
        let canonical = &self.canonical[projection.operation];
        canonical.validator.validate(&arguments)?;
        Ok(PreparedCall {
            operation: canonical.operation.name.clone(),
            variant: canonical.operation.variant.clone(),
            request: arguments,
        })
    }

    pub fn validate_prepared(&self, prepared: &PreparedCall) -> Result<(), ContractError> {
        let index = self
            .names
            .get(&prepared.operation)
            .ok_or_else(ContractError::invalid_arguments)?;
        let canonical = &self.canonical[*index];
        if prepared.variant != canonical.operation.variant {
            return Err(ContractError::invalid_arguments());
        }
        canonical.validator.validate(&prepared.request)
    }

    fn metadata(&self, projection: &Projection) -> Value {
        let operation = &self.canonical[projection.operation].operation;
        let mut metadata = projection.metadata.clone();
        let object = metadata.as_object_mut().expect("validated definition");
        object.insert("operation".into(), json!(operation.name));
        object.insert("variant".into(), json!(operation.variant));
        object.insert("tool".into(), json!(projection.exposure.tool));
        object.insert("action".into(), json!(projection.exposure.action));
        object.insert("inputSchema".into(), projection.schema.clone());
        object.insert("outputSchema".into(), operation.output_schema.clone());
        object.insert("description".into(), json!(projection.description));
        object.insert(
            "readOnly".into(),
            json!(read_only(&projection.metadata).unwrap_or(false)),
        );
        metadata
    }

    fn build_tools(&mut self, validators: &mut ValidatorCache) -> Result<(), ContractError> {
        for tool in self.tools.values_mut().flat_map(|tools| tools.values_mut()) {
            let first = &self.projections[tool.indices().next().expect("tool has an exposure")];
            let operation = &self.canonical[first.operation].operation;
            let description = operation
                .definition
                .get("toolDescription")
                .and_then(Value::as_str)
                .or_else(|| {
                    operation
                        .definition
                        .get("toolDescriptions")?
                        .get(&first.exposure.tool)?
                        .as_str()
                })
                .unwrap_or(&first.description);
            let schema = if tool.flat.is_some() {
                first.schema.clone()
            } else {
                let mut branches = Vec::new();
                for index in tool.indices() {
                    let projection = &self.projections[index];
                    let mut schema = projection.schema.clone();
                    add_action(
                        &mut schema,
                        projection
                            .exposure
                            .action
                            .as_deref()
                            .expect("grouped action"),
                    )?;
                    crate::schema::relocate(&mut schema, &format!("#/oneOf/{}", branches.len()))?;
                    branches.push(schema);
                }
                json!({"type": "object", "oneOf": branches})
            };
            let schema = tool_input_schema(schema)?;
            // Public discovery is validated too, including refs in grouped roots.
            validators.get(&schema).map_err(|error| {
                definition_context(error, &operation.name, "grouped tool schema")
            })?;
            let mut annotations = first
                .metadata
                .get("annotations")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            annotations.insert(
                "readOnlyHint".into(),
                json!(tool.indices().all(|index| {
                    read_only(&self.projections[index].metadata).unwrap_or(false)
                })),
            );
            tool.description = description.to_owned();
            tool.input_schema = schema;
            tool.annotations = annotations;
        }
        Ok(())
    }
}

fn tool_input_schema(mut schema: Value) -> Result<Value, ContractError> {
    if schema.get("type").and_then(Value::as_str) == Some("object") {
        return Ok(schema);
    }
    // Tool arguments must be objects, even when the canonical DTO has no root
    // type. Keep its constraints intact and its recursive refs in their scope.
    crate::schema::relocate(&mut schema, "#/allOf/0")?;
    Ok(json!({"type": "object", "allOf": [schema]}))
}

impl Projection {
    fn new(
        operation_index: usize,
        operation: &Operation,
        exposure: Exposure,
        validators: &mut ValidatorCache,
    ) -> Result<Self, ContractError> {
        if !valid_name(&exposure.tool)
            || exposure
                .action
                .as_ref()
                .is_some_and(|action| !valid_name(action))
        {
            return Err(ContractError::invalid_definition());
        }
        let canonical_schema = &operation.definition["inputSchema"];
        let base = exposure
            .fixed
            .get("action")
            .and_then(Value::as_str)
            .and_then(|action| operation.definition.get("actionDefinitions")?.get(action))
            .unwrap_or(&operation.definition);
        let base_schema = base
            .get("inputSchema")
            .ok_or_else(ContractError::invalid_definition)?;
        let mut properties = BTreeMap::new();
        collect_properties(
            base_schema,
            base_schema,
            &mut BTreeSet::new(),
            &mut properties,
        )?;
        let mut canonical_properties = BTreeMap::new();
        collect_properties(
            canonical_schema,
            canonical_schema,
            &mut BTreeSet::new(),
            &mut canonical_properties,
        )?;
        let mut forbidden: BTreeSet<_> = exposure.fixed.keys().cloned().collect();
        let mut targets = BTreeSet::new();
        for (external, canonical) in &exposure.renamed {
            if external.is_empty()
                || canonical.is_empty()
                || external == canonical
                || !targets.insert(canonical)
                || exposure.fixed.contains_key(canonical)
                || exposure.fixed.contains_key(external)
                || !properties.contains_key(canonical)
                || properties.contains_key(external)
                || exposure.renamed.contains_key(canonical)
                || (exposure.action.is_some() && external == "action")
            {
                return Err(ContractError::new(
                    "invalid_rename",
                    "The exposure rename conflicts with its public fields.",
                ));
            }
            forbidden.insert(canonical.clone());
        }
        for (fixed, value) in &exposure.fixed {
            if let Some(property) = canonical_schema
                .get("properties")
                .and_then(|properties| properties.get(fixed))
            {
                let schema = crate::schema::embedded(property, canonical_schema)?;
                if !validators.get(&schema)?.is_valid(value) {
                    return Err(ContractError::invalid_definition());
                }
            } else if !canonical_properties.is_empty() && !canonical_properties.contains_key(fixed)
            {
                return Err(ContractError::invalid_definition());
            }
        }
        if exposure.action.is_some() {
            forbidden.insert("action".into());
        }
        let external_fields: BTreeSet<_> = properties
            .keys()
            .filter(|key| !exposure.fixed.contains_key(*key))
            .map(|key| external_name(key, &exposure).to_owned())
            .filter(|key| !(exposure.action.is_some() && key == "action"))
            .collect();
        if let Some(fields) = &exposure.fields {
            if fields.iter().any(|field| {
                forbidden.contains(field)
                    || (!external_fields.is_empty() && !external_fields.contains(field))
            }) {
                return Err(ContractError::invalid_definition());
            }
            forbidden.extend(external_fields.difference(fields).cloned());
        }
        if exposure.defaults.keys().any(|field| {
            exposure.fixed.contains_key(field)
                || exposure
                    .renamed
                    .values()
                    .any(|canonical| canonical == field)
                || (!external_fields.is_empty() && !external_fields.contains(field))
        }) {
            return Err(ContractError::invalid_definition());
        }
        check_required_bindings(
            canonical_schema,
            canonical_schema,
            &exposure,
            &mut BTreeSet::new(),
        )?;
        let identity = exposure.fixed.is_empty()
            && exposure.renamed.is_empty()
            && exposure.defaults.is_empty()
            && exposure.fields.is_none();
        let mut schema = if identity && exposure.action.is_none() {
            base_schema.clone()
        } else {
            let mut projected = if identity {
                base_schema.clone()
            } else {
                project(
                    base_schema,
                    base_schema,
                    &exposure,
                    &mut BTreeSet::new(),
                    validators,
                )?
            };
            // Nested recursive values still use the complete canonical schema,
            // not the root request's hidden fields or renames.
            if projected.is_boolean() {
                projected = json!({"allOf": [projected]});
            }
            if crate::schema::has_references(&projected) {
                crate::schema::relocate_from(
                    &mut projected,
                    base_schema,
                    "#/$defs/__operation_contract_canonical",
                )?;
                let mut canonical = base_schema.clone();
                crate::schema::relocate(&mut canonical, "#/$defs/__operation_contract_canonical")?;
                projected
                    .as_object_mut()
                    .ok_or_else(ContractError::invalid_definition)?
                    .insert(
                        "$defs".into(),
                        json!({"__operation_contract_canonical": canonical}),
                    );
            }
            projected
        };
        let blocked: Vec<_> = forbidden
            .iter()
            .filter(|field| !(exposure.action.is_some() && field.as_str() == "action"))
            .map(|field| json!({"required": [field]}))
            .collect();
        if !blocked.is_empty() {
            let object = schema
                .as_object_mut()
                .ok_or_else(ContractError::invalid_definition)?;
            object
                .entry("allOf")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(ContractError::invalid_definition)?
                .push(json!({"not": {"anyOf": blocked}}));
        }
        let validator = if &schema == canonical_schema {
            None
        } else {
            Some(validators.get(&schema)?)
        };
        for (field, value) in &exposure.defaults {
            let canonical = exposure.renamed.get(field).unwrap_or(field);
            if let Some(property) = base_schema
                .get("properties")
                .and_then(|properties| properties.get(canonical))
            {
                let property = crate::schema::embedded(property, base_schema)?;
                if !validators.get(&property)?.is_valid(value) {
                    return Err(ContractError::invalid_definition());
                }
            }
        }
        let mut metadata = operation.definition.clone();
        let object = metadata
            .as_object_mut()
            .ok_or_else(ContractError::invalid_definition)?;
        if !std::ptr::eq(base, &operation.definition) {
            object.extend(
                base.as_object()
                    .ok_or_else(ContractError::invalid_definition)?
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        object.insert(
            "readOnly".into(),
            json!(
                read_only(base)
                    .or_else(|| read_only(&operation.definition))
                    .unwrap_or(false)
            ),
        );
        for key in [
            "inputSchema",
            "actionDefinitions",
            "toolDescription",
            "toolDescriptions",
        ] {
            object.remove(key);
        }
        if let Some(examples) = object.get_mut("examples") {
            let examples = examples
                .as_array_mut()
                .ok_or_else(ContractError::invalid_definition)?;
            *examples = examples
                .iter()
                .filter_map(|example| project_example(example, &exposure))
                .collect();
        }
        Ok(Self {
            operation: operation_index,
            exposure,
            schema,
            validator,
            forbidden,
            metadata,
            description: base
                .get("description")
                .or_else(|| operation.definition.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
        })
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte))
}

fn collect_properties<'a>(
    schema: &'a Value,
    root: &'a Value,
    seen: &mut BTreeSet<String>,
    properties: &mut BTreeMap<String, &'a Value>,
) -> Result<(), ContractError> {
    if let Some(map) = schema.get("properties").and_then(Value::as_object) {
        properties.extend(map.iter().map(|(k, v)| (k.clone(), v)));
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str)
        && seen.insert(reference.into())
    {
        collect_properties(
            crate::schema::resolve(root, reference)?,
            root,
            seen,
            properties,
        )?;
    }
    for key in ["allOf", "anyOf", "oneOf"] {
        if let Some(branches) = schema.get(key).and_then(Value::as_array) {
            for branch in branches {
                collect_properties(branch, root, seen, properties)?;
            }
        }
    }
    Ok(())
}

fn external_name<'a>(field: &'a str, exposure: &'a Exposure) -> &'a str {
    exposure
        .renamed
        .iter()
        .find(|(_, canonical)| canonical.as_str() == field)
        .map(|(external, _)| external.as_str())
        .unwrap_or(field)
}

// Only schemas applying to the request object are projected. Nested property
// schemas and recursive definitions remain canonical, so nested data is not
// accidentally renamed or stripped. Canonical validation remains authoritative.
fn project(
    schema: &Value,
    root: &Value,
    exposure: &Exposure,
    seen: &mut BTreeSet<String>,
    validators: &mut ValidatorCache,
) -> Result<Value, ContractError> {
    let Some(original) = schema.as_object() else {
        return Ok(schema.clone());
    };
    let mut result = original.clone();
    for key in ["$defs", "definitions", "$id", "$anchor", "$dynamicAnchor"] {
        result.remove(key);
    }
    if let Some(reference) = result.remove("$ref") {
        let reference = reference
            .as_str()
            .ok_or_else(ContractError::invalid_definition)?;
        if seen.insert(reference.into()) {
            let projected = project(
                crate::schema::resolve(root, reference)?,
                root,
                exposure,
                seen,
                validators,
            )?;
            result
                .entry("allOf")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(ContractError::invalid_definition)?
                .push(projected);
            seen.remove(reference);
        }
    }
    if let Some(properties) = result.get_mut("properties").and_then(Value::as_object_mut) {
        let mut external = Map::new();
        for (field, mut property) in std::mem::take(properties) {
            let name = external_name(&field, exposure);
            let hidden = exposure
                .fields
                .as_ref()
                .is_some_and(|fields| !fields.contains(name))
                || (exposure.action.is_some() && name == "action");
            if let Some(value) = exposure.fixed.get(&field).or_else(|| {
                if hidden {
                    exposure.defaults.get(name)
                } else {
                    None
                }
            }) {
                let binding = crate::schema::embedded(&property, root)?;
                if !validators.get(&binding)?.is_valid(value) {
                    return Ok(Value::Bool(false));
                }
            }
            if exposure.fixed.contains_key(&field) || hidden {
                continue;
            }
            if let Some(default) = exposure.defaults.get(name)
                && let Some(property) = property.as_object_mut()
            {
                property.insert("default".into(), default.clone());
            }
            external.insert(name.into(), property);
        }
        *properties = external;
    }
    if let Some(required) = result.get_mut("required").and_then(Value::as_array_mut) {
        let mut external = Vec::new();
        for field in required.iter() {
            let field = field
                .as_str()
                .ok_or_else(ContractError::invalid_definition)?;
            let name = external_name(field, exposure);
            let hidden = exposure.fixed.contains_key(field)
                || exposure
                    .fields
                    .as_ref()
                    .is_some_and(|fields| !fields.contains(name))
                || (exposure.action.is_some() && name == "action");
            if hidden
                && !exposure.fixed.contains_key(field)
                && !exposure.defaults.contains_key(name)
            {
                return Err(ContractError::new(
                    "unbound_required_field",
                    "A hidden required field needs a fixed binding or default.",
                ));
            }
            if !hidden && !exposure.defaults.contains_key(name) {
                external.push(Value::String(name.into()));
            }
        }
        *required = external;
    }
    for key in ["allOf", "anyOf", "oneOf"] {
        // allOf may include the already-projected root reference appended above.
        if let Some(branches) = original.get(key).and_then(Value::as_array) {
            let projected: Result<Vec<_>, _> = branches
                .iter()
                .map(|branch| project(branch, root, exposure, seen, validators))
                .collect();
            if key == "allOf" && original.contains_key("$ref") {
                let existing = result
                    .get_mut(key)
                    .and_then(Value::as_array_mut)
                    .ok_or_else(ContractError::invalid_definition)?;
                let reference = existing.pop();
                *existing = projected?;
                existing.extend(reference);
            } else {
                result.insert(key.into(), Value::Array(projected?));
            }
        }
    }
    // Conditional/dependency/property-name constraints involve canonical keys.
    // The final canonical validator enforces them after bindings and renames.
    for key in [
        "if",
        "then",
        "else",
        "dependentRequired",
        "dependentSchemas",
        "propertyNames",
        "minProperties",
        "maxProperties",
        "not",
    ] {
        result.remove(key);
    }
    if let Some(fields) = &exposure.fields {
        let properties = result
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(ContractError::invalid_definition)?;
        for field in fields {
            properties.entry(field.clone()).or_insert(Value::Bool(true));
        }
        result.insert("additionalProperties".into(), Value::Bool(false));
    }
    Ok(Value::Object(result))
}

fn add_action(schema: &mut Value, action: &str) -> Result<(), ContractError> {
    if schema == &Value::Bool(true) {
        *schema = json!({});
    }
    let object = schema
        .as_object_mut()
        .ok_or_else(ContractError::invalid_definition)?;
    let properties = object
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(ContractError::invalid_definition)?;
    properties.insert("action".into(), json!({"type": "string", "const": action}));
    object
        .entry("required")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(ContractError::invalid_definition)?
        .push(json!("action"));
    for key in ["allOf", "anyOf", "oneOf"] {
        if let Some(branches) = object.get_mut(key).and_then(Value::as_array_mut) {
            for branch in branches {
                if branch.is_object() {
                    add_action(branch, action)?;
                }
            }
        }
    }
    Ok(())
}

fn project_example(example: &Value, exposure: &Exposure) -> Option<Value> {
    let mut object = example.as_object()?.clone();
    if exposure
        .fixed
        .iter()
        .any(|(key, value)| object.get(key).is_some_and(|supplied| supplied != value))
    {
        return None;
    }
    for field in exposure.fixed.keys() {
        object.remove(field);
    }
    let mut projected = Map::new();
    for (field, value) in object {
        let external = external_name(&field, exposure);
        if exposure
            .fields
            .as_ref()
            .is_none_or(|fields| fields.contains(external))
        {
            projected.insert(external.into(), value);
        }
    }
    if let Some(action) = &exposure.action {
        projected.insert("action".into(), json!(action));
    }
    Some(Value::Object(projected))
}

fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .map(|(key, value)| (key, sorted(value)))
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.into_iter().map(sorted).collect()),
        value => value,
    }
}

#[derive(Default)]
struct ValidatorCache(BTreeMap<Vec<u8>, Arc<SchemaValidator>>);

impl ValidatorCache {
    fn get(&mut self, schema: &Value) -> Result<Arc<SchemaValidator>, ContractError> {
        let key = serde_json::to_vec(schema).map_err(|_| ContractError::invalid_definition())?;
        if let Some(validator) = self.0.get(&key) {
            return Ok(Arc::clone(validator));
        }
        let validator = Arc::new(SchemaValidator::new(schema)?);
        self.0.insert(key, Arc::clone(&validator));
        Ok(validator)
    }
}

fn check_required_bindings(
    schema: &Value,
    root: &Value,
    exposure: &Exposure,
    seen: &mut BTreeSet<String>,
) -> Result<(), ContractError> {
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for field in required {
            let field = field
                .as_str()
                .ok_or_else(ContractError::invalid_definition)?;
            let external = external_name(field, exposure);
            let hidden = exposure
                .fields
                .as_ref()
                .is_some_and(|fields| !fields.contains(external))
                || (exposure.action.is_some() && external == "action");
            if hidden
                && !exposure.fixed.contains_key(field)
                && !exposure.defaults.contains_key(external)
            {
                return Err(ContractError::new(
                    "unbound_required_field",
                    "A hidden required field needs a fixed binding or default.",
                ));
            }
        }
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str)
        && seen.insert(reference.into())
    {
        check_required_bindings(
            crate::schema::resolve(root, reference)?,
            root,
            exposure,
            seen,
        )?;
    }
    if let Some(branches) = schema.get("allOf").and_then(Value::as_array) {
        for branch in branches {
            check_required_bindings(branch, root, exposure, seen)?;
        }
    }
    Ok(())
}

fn read_only(definition: &Value) -> Option<bool> {
    definition
        .get("readOnly")
        .and_then(Value::as_bool)
        .or_else(|| {
            definition
                .get("annotations")?
                .get("readOnlyHint")?
                .as_bool()
        })
}

// Construction consumes trusted declaration metadata, never submitted call
// arguments. Only the validated operation name and a static stage are added.
fn definition_context(mut error: ContractError, operation: &str, stage: &str) -> ContractError {
    error.message = format!(
        "{} Definition operation: {operation}; stage: {stage}.",
        error.message
    );
    error
}
