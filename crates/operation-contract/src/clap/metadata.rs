use super::Error;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Presentation {
    pub after_help: Option<String>,
    #[serde(default)]
    pub required: Vec<String>,
    #[serde(default)]
    pub required_unless: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub conflicts: Vec<Vec<String>>,
    #[serde(default)]
    pub arguments: BTreeMap<String, Argument>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Argument {
    pub long: Option<String>,
    pub help: Option<String>,
    pub json_file: Option<JsonFile>,
    pub values: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JsonFile {
    pub long: String,
    pub help: Option<String>,
}

impl Presentation {
    pub fn read(value: Option<&Value>, fields: &BTreeSet<String>) -> Result<Self, Error> {
        let result: Self = match value {
            None => Self::default(),
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|_| Error::new("invalid cli presentation metadata"))?,
        };
        let check = |field: &String| {
            if fields.contains(field) {
                Ok(())
            } else {
                Err(Error::new(format!(
                    "cli metadata refers to unselected field {field}"
                )))
            }
        };
        let mut required = BTreeSet::new();
        for field in &result.required {
            check(field)?;
            if !required.insert(field) {
                return Err(Error::new(format!("duplicate cli required field {field}")));
            }
        }
        for (field, alternatives) in &result.required_unless {
            check(field)?;
            if alternatives.is_empty() || required.contains(field) {
                return Err(Error::new(format!(
                    "conflicting cli requirement for {field}"
                )));
            }
            let mut seen = BTreeSet::new();
            for alternative in alternatives {
                check(alternative)?;
                if alternative == field || !seen.insert(alternative) {
                    return Err(Error::new(format!(
                        "invalid cli required_unless for {field}"
                    )));
                }
            }
        }
        let mut pairs = BTreeSet::new();
        for group in &result.conflicts {
            if group.len() < 2 {
                return Err(Error::new("cli conflict groups need at least two fields"));
            }
            let mut seen = BTreeSet::new();
            for field in group {
                check(field)?;
                if !seen.insert(field) {
                    return Err(Error::new(format!("duplicate cli conflict field {field}")));
                }
            }
            for (index, left) in group.iter().enumerate() {
                for right in &group[index + 1..] {
                    let pair = if left < right {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    if !pairs.insert(pair) || (required.contains(left) && required.contains(right))
                    {
                        return Err(Error::new("conflicting cli conflict declarations"));
                    }
                }
            }
        }
        for (field, argument) in &result.arguments {
            check(field)?;
            if let Some(values) = &argument.values {
                let unique: BTreeSet<_> = values.iter().collect();
                if values.is_empty() || unique.len() != values.len() {
                    return Err(Error::new(format!("invalid cli values for {field}")));
                }
            }
        }
        Ok(result)
    }
}

pub(crate) fn check_long(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        || matches!(name, "help" | "version")
    {
        return Err(Error::new(format!(
            "unsupported or reserved cli long name {name}"
        )));
    }
    Ok(())
}
