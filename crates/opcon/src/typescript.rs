use crate::{ContractError, SchemaValidator};
use serde_json::Value;
use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::{Config, TS, TypeVisitor};

/// Matches the lossless JavaScript codec, including omitted undefined object
/// properties. Undefined is not a JSON value or an accepted array element.
/// Ordinary JSON.parse cannot preserve full-width integer identifiers.
pub const TYPESCRIPT_JSON_VALUE: &str = "export type JsonValue = null | boolean | number | bigint | string | JsonValue[] | { [key: string]: JsonValue | undefined };\n";

/// In-memory ts-rs export. No generated files, environment settings, or imports.
pub struct TypeScript {
    config: Config,
    seen: BTreeSet<TypeId>,
    declarations: BTreeMap<String, String>,
    error: Option<ContractError>,
}

impl Default for TypeScript {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeScript {
    pub fn new() -> Self {
        Self {
            config: Config::new().with_large_int("number | bigint"),
            seen: BTreeSet::new(),
            declarations: BTreeMap::new(),
            error: None,
        }
    }

    pub fn add<T: TS + 'static + ?Sized>(&mut self) -> Result<(), ContractError> {
        self.visit::<T>();
        self.error.clone().map_or(Ok(()), Err)
    }

    pub fn finish(self) -> Result<String, ContractError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let mut result = String::from(TYPESCRIPT_JSON_VALUE);
        for declaration in self.declarations.values() {
            result.push_str("export ");
            result.push_str(declaration);
            result.push('\n');
        }
        Ok(result)
    }
}

impl TypeVisitor for TypeScript {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        if T::output_path().is_some() {
            let name = T::ident(&self.config);
            let declaration = T::decl(&self.config);
            // ts-rs's built-in serde_json shadow uses a number-only JsonValue.
            // Replace that common alias with our lossless recursive definition.
            if name == "JsonValue" && declaration == <Value as TS>::decl(&self.config) {
                return;
            }
            if name == "JsonValue"
                || self
                    .declarations
                    .get(&name)
                    .is_some_and(|previous| previous != &declaration)
            {
                self.error = Some(ContractError::new(
                    "typescript_name_collision",
                    "Wire types have conflicting TypeScript names.",
                ));
                return;
            }
            self.declarations.insert(name, declaration);
        }
        T::visit_dependencies(self);
    }
}

/// Export structural TypeScript aliases for a projected JSON Schema.
///
/// References, recursion, tuples, optional fields and lossless integers retain
/// their wire shapes. Pattern/range/dependency constraints remain runtime schema
/// checks; TypeScript cannot express them. The caller supplies the common
/// `JsonValue` alias, normally with the generated contract's `typescript()`.
pub fn typescript_binding(name: &str, schema: &Value) -> Result<String, ContractError> {
    if !identifier(name) || name == "JsonValue" {
        return Err(ContractError::invalid_definition());
    }
    SchemaValidator::new(schema)?;
    let mut generator = Binding {
        root: schema,
        name,
        references: BTreeMap::new(),
        pending: Vec::new(),
    };
    let value = generator.expression(schema)?;
    let mut output = format!("export type {name} = {value};\n");
    let mut next = 0;
    while next < generator.pending.len() {
        let (alias, schema) = generator.pending[next].clone();
        next += 1;
        let value = generator.expression(schema)?;
        output.push_str(&format!("export type {alias} = {value};\n"));
    }
    Ok(output)
}

fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

struct Binding<'a> {
    root: &'a Value,
    name: &'a str,
    references: BTreeMap<String, String>,
    pending: Vec<(String, &'a Value)>,
}

impl<'a> Binding<'a> {
    fn expression(&mut self, schema: &'a Value) -> Result<String, ContractError> {
        if schema == &Value::Bool(false) {
            return Ok("never".into());
        }
        if schema == &Value::Bool(true) {
            return Ok("JsonValue".into());
        }
        let mut intersections = Vec::new();
        for key in ["$ref", "$dynamicRef"] {
            if let Some(reference) = schema.get(key).and_then(Value::as_str) {
                let alias = if reference == "#" {
                    self.name.into()
                } else if let Some(alias) = self.references.get(reference) {
                    alias.clone()
                } else {
                    let alias = format!("{}Ref{}", self.name, self.references.len());
                    self.references.insert(reference.into(), alias.clone());
                    self.pending
                        .push((alias.clone(), crate::schema::resolve(self.root, reference)?));
                    alias
                };
                intersections.push(alias);
            }
        }
        if let Some(value) = schema.get("const") {
            intersections.push(literal(value));
        }
        if let Some(values) = schema.get("enum").and_then(Value::as_array) {
            intersections.push(union(values.iter().map(literal).collect()));
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(branches) = schema.get(key).and_then(Value::as_array) {
                let mut types = Vec::new();
                for branch in branches {
                    types.push(self.expression(branch)?);
                }
                intersections.push(union(types));
            }
        }
        if let Some(branches) = schema.get("allOf").and_then(Value::as_array) {
            for branch in branches {
                intersections.push(self.expression(branch)?);
            }
        }
        if let Some(types) = schema.get("type").and_then(Value::as_array) {
            let mut members = Vec::new();
            for ty in types {
                members.push(self.typed(
                    ty.as_str().ok_or_else(ContractError::invalid_definition)?,
                    schema,
                )?);
            }
            intersections.push(union(members));
        } else if let Some(ty) = schema.get("type").and_then(Value::as_str) {
            intersections.push(self.typed(ty, schema)?);
        } else if schema.get("properties").is_some()
            || schema.get("additionalProperties").is_some()
            || schema.get("required").is_some()
        {
            intersections.push(self.typed("object", schema)?);
        } else if schema.get("prefixItems").is_some() || schema.get("items").is_some() {
            intersections.push(self.typed("array", schema)?);
        }
        intersections.retain(|ty| ty != "JsonValue");
        Ok(if intersections.is_empty() {
            "JsonValue".into()
        } else {
            intersections
                .into_iter()
                .map(|ty| format!("({ty})"))
                .collect::<Vec<_>>()
                .join(" & ")
        })
    }

    fn typed(&mut self, ty: &str, schema: &'a Value) -> Result<String, ContractError> {
        Ok(match ty {
            "null" => "null".into(),
            "boolean" => "boolean".into(),
            "string" => "string".into(),
            "number" => "number".into(),
            "integer" => {
                let lower = schema
                    .get("minimum")
                    .or_else(|| schema.get("exclusiveMinimum"))
                    .and_then(Value::as_f64);
                let upper = schema
                    .get("maximum")
                    .or_else(|| schema.get("exclusiveMaximum"))
                    .and_then(Value::as_f64);
                if lower.is_some_and(|n| n >= -9_007_199_254_740_991.0)
                    && upper.is_some_and(|n| n <= 9_007_199_254_740_991.0)
                {
                    "number".into()
                } else {
                    "number | bigint".into()
                }
            }
            "array" => {
                if let Some(prefix) = schema.get("prefixItems").and_then(Value::as_array) {
                    let required =
                        schema.get("minItems").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let max = schema
                        .get("maxItems")
                        .and_then(Value::as_u64)
                        .map(|v| v as usize);
                    let mut fields = Vec::new();
                    for (index, item) in prefix.iter().enumerate() {
                        if max.is_some_and(|max| index >= max) {
                            break;
                        }
                        let item = self.expression(item)?;
                        fields.push(if index < required {
                            item
                        } else {
                            format!("({item})?")
                        });
                    }
                    if schema.get("items") != Some(&Value::Bool(false))
                        && max.is_none_or(|max| max > prefix.len())
                    {
                        let rest = match schema.get("items") {
                            Some(items) => self.expression(items)?,
                            None => "JsonValue".into(),
                        };
                        fields.push(format!("...({rest})[]"));
                    }
                    format!("[{}]", fields.join(", "))
                } else {
                    let item = match schema.get("items") {
                        Some(items) => self.expression(items)?,
                        None => "JsonValue".into(),
                    };
                    format!("({item})[]")
                }
            }
            "object" => {
                let required: BTreeSet<_> = schema
                    .get("required")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let mut fields = Vec::new();
                let mut explicit = BTreeSet::new();
                if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                    for (name, property) in properties {
                        explicit.insert(name.as_str());
                        let name_literal = serde_json::to_string(name)
                            .map_err(|_| ContractError::invalid_definition())?;
                        let ty = self.expression(property)?;
                        fields.push(format!(
                            "{name_literal}{}: {ty}",
                            if required.contains(name.as_str()) {
                                ""
                            } else {
                                "?"
                            }
                        ));
                    }
                }
                for name in required.difference(&explicit) {
                    let name = serde_json::to_string(name)
                        .map_err(|_| ContractError::invalid_definition())?;
                    fields.push(format!("{name}: JsonValue"));
                }
                if schema.get("additionalProperties") != Some(&Value::Bool(false)) {
                    let additional = match schema.get("additionalProperties") {
                        Some(value) => self.expression(value)?,
                        None => "JsonValue".into(),
                    };
                    // An index signature also applies to declared keys. Use a
                    // sound open union rather than an impossible intersection.
                    let index = if fields.is_empty() {
                        additional
                    } else {
                        "JsonValue | undefined".into()
                    };
                    fields.push(format!("[key: string]: {index}"));
                }
                format!("{{ {} }}", fields.join("; "))
            }
            _ => return Err(ContractError::invalid_definition()),
        })
    }
}

fn union(mut values: Vec<String>) -> String {
    values.sort();
    values.dedup();
    if values.is_empty() {
        "never".into()
    } else {
        values
            .into_iter()
            .map(|v| format!("({v})"))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

fn literal(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(value) => value.to_string(),
        Value::String(value) => serde_json::to_string(value).expect("JSON string"),
        Value::Number(value) => {
            let text = value.to_string();
            if !text.contains(['.', 'e', 'E']) {
                if value
                    .as_i64()
                    .is_some_and(|v| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&v))
                {
                    format!("{text} | {text}n")
                } else {
                    format!("{text}n")
                }
            } else {
                "number".into()
            }
        }
        Value::Array(_) | Value::Object(_) => "JsonValue".into(),
    }
}
