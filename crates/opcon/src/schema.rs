use crate::ContractError;
use serde_json::Value;
use std::collections::BTreeSet;

/// A compiled, thread-safe Draft 2020-12 schema. All resolution is offline.
pub struct SchemaValidator(jsonschema::Validator);

impl SchemaValidator {
    pub fn new(schema: &Value) -> Result<Self, ContractError> {
        check_references(schema)?;
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .offline()
            .build(schema)
            .map(Self)
            .map_err(|_| ContractError::invalid_definition())
    }

    /// Compile a field schema while preserving its original document's local references.
    pub fn for_subschema(schema: &Value, root: &Value) -> Result<Self, ContractError> {
        Self::new(&embedded(schema, root)?)
    }

    pub fn is_valid(&self, value: &Value) -> bool {
        self.0.is_valid(value)
    }

    pub fn validate(&self, value: &Value) -> Result<(), ContractError> {
        if self.is_valid(value) {
            Ok(())
        } else {
            Err(ContractError::invalid_arguments())
        }
    }
}

// Walk schema positions, not arbitrary defaults, examples, enum members or
// application annotations. A JSON value can legitimately contain a "$ref" key.
fn children(schema: &Value) -> impl Iterator<Item = &Value> {
    let mut result = Vec::new();
    if let Some(object) = schema.as_object() {
        for key in [
            "$defs",
            "definitions",
            "properties",
            "patternProperties",
            "dependentSchemas",
        ] {
            if let Some(map) = object.get(key).and_then(Value::as_object) {
                result.extend(map.values());
            }
        }
        for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
            if let Some(array) = object.get(key).and_then(Value::as_array) {
                result.extend(array);
            }
        }
        for key in [
            "additionalProperties",
            "unevaluatedProperties",
            "propertyNames",
            "items",
            "contains",
            "unevaluatedItems",
            "not",
            "if",
            "then",
            "else",
            "contentSchema",
        ] {
            if let Some(value) = object.get(key) {
                result.push(value);
            }
        }
    }
    result.into_iter()
}

fn check_references(root: &Value) -> Result<(), ContractError> {
    fn collect<'a>(
        schema: &'a Value,
        anchors: &mut BTreeSet<&'a str>,
        refs: &mut Vec<&'a str>,
    ) -> Result<(), ContractError> {
        if !schema.is_object() && !schema.is_boolean() {
            return Err(ContractError::invalid_definition());
        }
        for key in ["$anchor", "$dynamicAnchor"] {
            if let Some(anchor) = schema.get(key) {
                let anchor = anchor
                    .as_str()
                    .ok_or_else(ContractError::invalid_definition)?;
                if key == "$dynamicAnchor"
                    && schema.get("$anchor").and_then(Value::as_str) == Some(anchor)
                {
                    continue;
                }
                if !anchors.insert(anchor) {
                    return Err(ContractError::invalid_definition());
                }
            }
        }
        for key in ["$ref", "$dynamicRef"] {
            if let Some(reference) = schema.get(key) {
                refs.push(
                    reference
                        .as_str()
                        .ok_or_else(ContractError::invalid_definition)?,
                );
            }
        }
        for child in children(schema) {
            collect(child, anchors, refs)?;
        }
        Ok(())
    }
    let mut anchors = BTreeSet::new();
    let mut refs = Vec::new();
    collect(root, &mut anchors, &mut refs)?;
    for reference in refs {
        let Some(fragment) = reference.strip_prefix('#') else {
            return Err(ContractError::new(
                "external_reference",
                "External schema references are not permitted.",
            ));
        };
        if fragment.is_empty() {
            continue;
        }
        if fragment.starts_with('/') {
            // Percent encoding in fragments is decoded by the schema compiler.
            // Decode it here too, so unresolved refs in unused definitions fail.
            let pointer = decode_fragment(fragment)?;
            let target = root
                .pointer(&pointer)
                .ok_or_else(ContractError::invalid_definition)?;
            if !target.is_object() && !target.is_boolean() {
                return Err(ContractError::invalid_definition());
            }
        } else if !anchors.contains(fragment) {
            return Err(ContractError::invalid_definition());
        }
    }
    Ok(())
}

fn decode_fragment(fragment: &str) -> Result<String, ContractError> {
    let mut bytes = Vec::with_capacity(fragment.len());
    let mut input = fragment.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = input.next().and_then(|v| (v as char).to_digit(16));
            let low = input.next().and_then(|v| (v as char).to_digit(16));
            match (high, low) {
                (Some(high), Some(low)) => bytes.push((high * 16 + low) as u8),
                _ => return Err(ContractError::invalid_definition()),
            }
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).map_err(|_| ContractError::invalid_definition())
}

pub(crate) fn resolve<'a>(root: &'a Value, reference: &str) -> Result<&'a Value, ContractError> {
    if reference == "#" {
        return Ok(root);
    }
    if let Some(pointer) = reference.strip_prefix('#').filter(|s| s.starts_with('/')) {
        return root
            .pointer(&decode_fragment(pointer)?)
            .ok_or_else(ContractError::invalid_definition);
    }
    fn anchor<'a>(schema: &'a Value, name: &str) -> Option<&'a Value> {
        if schema.get("$anchor").and_then(Value::as_str) == Some(name)
            || schema.get("$dynamicAnchor").and_then(Value::as_str) == Some(name)
        {
            return Some(schema);
        }
        children(schema).find_map(|child| anchor(child, name))
    }
    reference
        .strip_prefix('#')
        .and_then(|name| anchor(root, name))
        .ok_or_else(ContractError::invalid_definition)
}

// Move a self-contained schema beneath another schema without breaking local
// pointers, anchors, or recursion. Only actual schema positions are visited.
pub(crate) fn relocate(schema: &mut Value, prefix: &str) -> Result<(), ContractError> {
    let anchors = anchors(schema);
    relocate_with(schema, prefix, &anchors)
}

pub(crate) fn relocate_from(
    schema: &mut Value,
    root: &Value,
    prefix: &str,
) -> Result<(), ContractError> {
    relocate_with(schema, prefix, &anchors(root))
}

fn relocate_with(
    schema: &mut Value,
    prefix: &str,
    anchors: &std::collections::BTreeMap<String, String>,
) -> Result<(), ContractError> {
    walk_mut(schema, "", &mut |schema, _| {
        let Some(object) = schema.as_object_mut() else {
            return Ok(());
        };
        for key in ["$ref", "$dynamicRef"] {
            if let Some(reference) = object.get_mut(key) {
                let fragment = reference
                    .as_str()
                    .and_then(|value| value.strip_prefix('#'))
                    .ok_or_else(ContractError::invalid_definition)?;
                let pointer = if fragment.is_empty() {
                    String::new()
                } else if fragment.starts_with('/') {
                    decode_fragment(fragment)?
                } else {
                    anchors
                        .get(fragment)
                        .cloned()
                        .ok_or_else(ContractError::invalid_definition)?
                };
                *reference = Value::String(format!("{prefix}{pointer}"));
            }
        }
        for key in ["$id", "$anchor", "$dynamicAnchor"] {
            object.remove(key);
        }
        Ok(())
    })
}

fn walk_mut(
    schema: &mut Value,
    pointer: &str,
    visit: &mut impl FnMut(&mut Value, &str) -> Result<(), ContractError>,
) -> Result<(), ContractError> {
    visit(schema, pointer)?;
    let Some(object) = schema.as_object_mut() else {
        return Ok(());
    };
    for key in [
        "$defs",
        "definitions",
        "properties",
        "patternProperties",
        "dependentSchemas",
    ] {
        if let Some(map) = object.get_mut(key).and_then(Value::as_object_mut) {
            for (name, schema) in map {
                let name = name.replace('~', "~0").replace('/', "~1");
                walk_mut(schema, &format!("{pointer}/{key}/{name}"), visit)?;
            }
        }
    }
    for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
        if let Some(array) = object.get_mut(key).and_then(Value::as_array_mut) {
            for (index, schema) in array.iter_mut().enumerate() {
                walk_mut(schema, &format!("{pointer}/{key}/{index}"), visit)?;
            }
        }
    }
    for key in [
        "additionalProperties",
        "unevaluatedProperties",
        "propertyNames",
        "items",
        "contains",
        "unevaluatedItems",
        "not",
        "if",
        "then",
        "else",
        "contentSchema",
    ] {
        if let Some(schema) = object.get_mut(key) {
            walk_mut(schema, &format!("{pointer}/{key}"), visit)?;
        }
    }
    Ok(())
}

fn anchors(schema: &Value) -> std::collections::BTreeMap<String, String> {
    fn collect(
        schema: &Value,
        pointer: &str,
        result: &mut std::collections::BTreeMap<String, String>,
    ) {
        for key in ["$anchor", "$dynamicAnchor"] {
            if let Some(anchor) = schema.get(key).and_then(Value::as_str) {
                result.insert(anchor.into(), pointer.into());
            }
        }
        for key in [
            "$defs",
            "definitions",
            "properties",
            "patternProperties",
            "dependentSchemas",
        ] {
            if let Some(map) = schema.get(key).and_then(Value::as_object) {
                for (name, child) in map {
                    let name = name.replace('~', "~0").replace('/', "~1");
                    collect(child, &format!("{pointer}/{key}/{name}"), result);
                }
            }
        }
        for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
            if let Some(array) = schema.get(key).and_then(Value::as_array) {
                for (index, child) in array.iter().enumerate() {
                    collect(child, &format!("{pointer}/{key}/{index}"), result);
                }
            }
        }
        for key in [
            "additionalProperties",
            "unevaluatedProperties",
            "propertyNames",
            "items",
            "contains",
            "unevaluatedItems",
            "not",
            "if",
            "then",
            "else",
            "contentSchema",
        ] {
            if let Some(child) = schema.get(key) {
                collect(child, &format!("{pointer}/{key}"), result);
            }
        }
    }
    let mut result = std::collections::BTreeMap::new();
    collect(schema, "", &mut result);
    result
}

pub(crate) fn has_references(schema: &Value) -> bool {
    schema.get("$ref").is_some()
        || schema.get("$dynamicRef").is_some()
        || children(schema).any(has_references)
}

/// Validate a subschema with its original document's reference scope intact.
pub(crate) fn embedded(schema: &Value, root: &Value) -> Result<Value, ContractError> {
    if !has_references(schema) {
        return Ok(schema.clone());
    }
    let mut schema = schema.clone();
    relocate_from(&mut schema, root, "#/$defs/__operation_contract_root")?;
    let mut root = root.clone();
    relocate(&mut root, "#/$defs/__operation_contract_root")?;
    schema.as_object_mut().expect("schema object").insert(
        "$defs".into(),
        serde_json::json!({"__operation_contract_root": root}),
    );
    Ok(schema)
}
