use crate::Error;
use clap::{
    Arg, Command,
    builder::{PossibleValue, TypedValueParser},
    error::ErrorKind,
};
use operation_contract::SchemaValidator;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Type {
    Null,
    Boolean,
    Integer,
    Number,
    String,
    Object,
    Array,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Boolean,
    Integer,
    Number,
    String,
    Json,
}

#[derive(Default)]
pub(crate) struct Properties {
    pub fields: BTreeMap<String, Value>,
    pub required: BTreeSet<String>,
}

pub(crate) fn properties(root: &Value) -> Result<Properties, Error> {
    fn collect(
        schema: &Value,
        root: &Value,
        seen: &mut BTreeSet<String>,
        result: &mut Properties,
    ) -> Result<(), Error> {
        if schema.is_boolean() {
            return Ok(());
        }
        if !schema.is_object() {
            return Err(Error::new("CLI request schemas need an object shape"));
        }
        for key in ["oneOf", "anyOf"] {
            if let Some(branches) = schema.get(key).and_then(Value::as_array) {
                for branch in branches {
                    let mut properties = Properties::default();
                    collect(branch, root, seen, &mut properties)?;
                    if !properties.fields.is_empty() {
                        return Err(Error::new(
                            "CLI request unions cannot declare alternative property shapes",
                        ));
                    }
                }
            }
        }
        if schema.get("$dynamicRef").is_some() {
            return Err(Error::new(
                "dynamic root references are not supported by CLI discovery",
            ));
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            if !seen.insert(reference.into()) {
                return Err(Error::new("recursive CLI request roots are not supported"));
            }
            collect(resolve(root, reference)?, root, seen, result)?;
            seen.remove(reference);
        }
        if let Some(fields) = schema.get("properties").and_then(Value::as_object) {
            for (name, field) in fields {
                if let Some(previous) = result.fields.get_mut(name) {
                    *previous = json!({"allOf":[previous.clone(), field]});
                } else {
                    result.fields.insert(name.clone(), field.clone());
                }
            }
        }
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for field in required {
                result.required.insert(
                    field
                        .as_str()
                        .ok_or_else(|| Error::new("invalid required field"))?
                        .into(),
                );
            }
        }
        if let Some(branches) = schema.get("allOf").and_then(Value::as_array) {
            for branch in branches {
                collect(branch, root, seen, result)?;
            }
        }
        Ok(())
    }
    let mut result = Properties::default();
    collect(root, root, &mut BTreeSet::new(), &mut result)?;
    let types = types(root, root, &mut BTreeSet::new())?;
    if types != Some(BTreeSet::from([Type::Object])) {
        return Err(Error::new("CLI request schemas must describe an object"));
    }
    if result
        .required
        .iter()
        .any(|field| !result.fields.contains_key(field))
    {
        return Err(Error::new(
            "a required CLI field has no projected property schema",
        ));
    }
    Ok(result)
}

fn resolve<'a>(root: &'a Value, reference: &str) -> Result<&'a Value, Error> {
    if reference == "#" {
        return Ok(root);
    }
    // The validator owns resolution and validation. Discovery supports plain
    // local JSON pointers only; it never guesses a type for other references.
    let pointer = reference
        .strip_prefix('#')
        .filter(|value| value.starts_with('/') && !value.contains('%'))
        .ok_or_else(|| {
            Error::new("CLI discovery supports plain local JSON pointer references only")
        })?;
    root.pointer(pointer)
        .ok_or_else(|| Error::new("unresolved CLI schema pointer"))
}

fn value_type(value: &Value) -> Type {
    match value {
        Value::Null => Type::Null,
        Value::Bool(_) => Type::Boolean,
        Value::Number(number) if number.as_i64().is_some() || number.as_u64().is_some() => {
            Type::Integer
        }
        Value::Number(_) => Type::Number,
        Value::String(_) => Type::String,
        Value::Array(_) => Type::Array,
        Value::Object(_) => Type::Object,
    }
}

fn types(
    schema: &Value,
    root: &Value,
    seen: &mut BTreeSet<String>,
) -> Result<Option<BTreeSet<Type>>, Error> {
    fn intersect(result: &mut Option<BTreeSet<Type>>, next: Option<BTreeSet<Type>>) {
        if let Some(next) = next {
            if let Some(result) = result {
                result.retain(|kind| next.contains(kind));
            } else {
                *result = Some(next);
            }
        }
    }
    let mut result = None;
    if let Some(value) = schema.get("type") {
        let names: Vec<_> = match value {
            Value::String(name) => vec![name.as_str()],
            Value::Array(names) => names
                .iter()
                .map(|name| {
                    name.as_str()
                        .ok_or_else(|| Error::new("invalid schema type"))
                })
                .collect::<Result<_, _>>()?,
            _ => return Err(Error::new("invalid schema type")),
        };
        let mut kinds = BTreeSet::new();
        for name in names {
            let kind = match name {
                "null" => Type::Null,
                "boolean" => Type::Boolean,
                "integer" => Type::Integer,
                "number" => {
                    kinds.insert(Type::Integer);
                    Type::Number
                }
                "string" => Type::String,
                "object" => Type::Object,
                "array" => Type::Array,
                _ => return Err(Error::new("unsupported schema type")),
            };
            kinds.insert(kind);
        }
        result = Some(kinds);
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        intersect(&mut result, Some(values.iter().map(value_type).collect()));
    }
    if let Some(value) = schema.get("const") {
        intersect(&mut result, Some(BTreeSet::from([value_type(value)])));
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        if !seen.insert(reference.into()) {
            return Err(Error::new(
                "recursive scalar CLI schema references are not supported",
            ));
        }
        intersect(&mut result, types(resolve(root, reference)?, root, seen)?);
        seen.remove(reference);
    }
    if schema.get("$dynamicRef").is_some() {
        return Err(Error::new(
            "dynamic field references are not supported by CLI discovery",
        ));
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(branches) = schema.get(key).and_then(Value::as_array) {
            let mut union = Some(BTreeSet::new());
            for branch in branches {
                match (types(branch, root, seen)?, union.as_mut()) {
                    (Some(kinds), Some(union)) => union.extend(kinds),
                    (None, _) => union = None,
                    _ => {}
                }
            }
            intersect(&mut result, union);
        }
    }
    if let Some(branches) = schema.get("allOf").and_then(Value::as_array) {
        for branch in branches {
            intersect(&mut result, types(branch, root, seen)?);
        }
    }
    Ok(result)
}

pub(crate) fn annotation<'a>(
    schema: &'a Value,
    root: &'a Value,
    key: &str,
) -> Result<Option<&'a Value>, Error> {
    fn find<'a>(
        schema: &'a Value,
        root: &'a Value,
        key: &str,
        seen: &mut BTreeSet<String>,
    ) -> Result<Option<&'a Value>, Error> {
        if let Some(value) = schema.get(key) {
            return Ok(Some(value));
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            if seen.insert(reference.into()) {
                let found = find(resolve(root, reference)?, root, key, seen)?;
                seen.remove(reference);
                if found.is_some() {
                    return Ok(found);
                }
            }
        }
        if let Some(branches) = schema.get("allOf").and_then(Value::as_array) {
            for branch in branches {
                if let Some(value) = find(branch, root, key, seen)? {
                    return Ok(Some(value));
                }
            }
        }
        Ok(None)
    }
    find(schema, root, key, &mut BTreeSet::new())
}

#[derive(Clone)]
pub(crate) struct FieldParser {
    pub kind: Kind,
    validator: Arc<SchemaValidator>,
    values: Option<Vec<String>>,
    choices: Option<Vec<String>>,
}

impl FieldParser {
    pub fn new(schema: &Value, root: &Value, values: Option<Vec<String>>) -> Result<Self, Error> {
        let kinds = types(schema, root, &mut BTreeSet::new())?
            .filter(|kinds| !kinds.is_empty())
            .ok_or_else(|| {
                Error::new("unconstrained or impossible CLI fields are not supported")
            })?;
        let validator = Arc::new(
            SchemaValidator::for_subschema(schema, root)
                .map_err(|_| Error::new("could not compile projected CLI field schema"))?,
        );
        let kind = if let Some(values) = &values {
            if values
                .iter()
                .any(|value| !validator.is_valid(&Value::String(value.clone())))
            {
                return Err(Error::new("cli values must narrow valid schema strings"));
            }
            Kind::String
        } else if kinds == BTreeSet::from([Type::Boolean]) {
            Kind::Boolean
        } else if kinds == BTreeSet::from([Type::Integer]) {
            Kind::Integer
        } else if kinds == BTreeSet::from([Type::Number, Type::Integer])
            || kinds == BTreeSet::from([Type::Number])
        {
            Kind::Number
        } else if kinds == BTreeSet::from([Type::String]) {
            Kind::String
        } else {
            Kind::Json
        };
        let choices = if let Some(values) = &values {
            Some(values.clone())
        } else {
            annotation(schema, root, "enum")?
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .map(|value| match value {
                            Value::String(value) if kind == Kind::String => value.clone(),
                            _ => value.to_string(),
                        })
                        .collect()
                })
        };
        Ok(Self {
            kind,
            validator,
            values,
            choices,
        })
    }

    pub fn validate(&self, value: &Value) -> bool {
        self.validator.is_valid(value)
            && self.values.as_ref().is_none_or(|values| {
                value
                    .as_str()
                    .is_some_and(|value| values.iter().any(|allowed| allowed == value))
            })
    }

    fn parse(&self, text: &str) -> Result<Value, &'static str> {
        let value = match self.kind {
            Kind::String => Value::String(text.into()),
            Kind::Integer => integer(text).ok_or("expected a signed or unsigned 64-bit integer")?,
            Kind::Number => {
                let value: Value =
                    serde_json::from_str(text).map_err(|_| "expected a JSON number")?;
                if !value.is_number() {
                    return Err("expected a JSON number");
                }
                if !text.contains(['.', 'e', 'E']) {
                    if value.as_i64().is_none() && value.as_u64().is_none() {
                        return Err("integer is outside the 64-bit range");
                    }
                } else {
                    let number: f64 = text.parse().map_err(|_| "expected a finite number")?;
                    let nonzero = text
                        .split(['e', 'E'])
                        .next()
                        .unwrap_or(text)
                        .bytes()
                        .any(|byte| matches!(byte, b'1'..=b'9'));
                    if !number.is_finite() || (number == 0.0 && nonzero) {
                        return Err("number is not representable as a finite floating value");
                    }
                }
                value
            }
            Kind::Boolean | Kind::Json => {
                serde_json::from_str(text).map_err(|_| "expected inline JSON")?
            }
        };
        if self.validate(&value) {
            Ok(value)
        } else {
            Err("value does not satisfy the projected field schema")
        }
    }
}

fn integer(text: &str) -> Option<Value> {
    // JSON syntax excludes plus signs and leading zeroes. Never pass an integer through f64.
    let value: Value = serde_json::from_str(text).ok()?;
    if value.as_i64().is_some() || value.as_u64().is_some() {
        Some(value)
    } else {
        None
    }
}

impl TypedValueParser for FieldParser {
    type Value = Value;

    fn parse_ref(
        &self,
        command: &Command,
        argument: Option<&Arg>,
        value: &OsStr,
    ) -> Result<Value, clap::Error> {
        let parsed = value
            .to_str()
            .ok_or("expected UTF-8 input")
            .and_then(|value| self.parse(value));
        parsed.map_err(|reason| {
            let name = argument.and_then(Arg::get_long).unwrap_or("argument");
            clap::Error::raw(
                ErrorKind::ValueValidation,
                format!("Invalid --{name}: {reason}.\n"),
            )
            .with_cmd(command)
        })
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        self.choices.as_ref().map(|values| {
            Box::new(values.iter().cloned().map(PossibleValue::new))
                as Box<dyn Iterator<Item = PossibleValue>>
        })
    }
}
