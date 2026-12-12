use crate::{
    Error, Invocation,
    metadata::{Presentation, check_long},
    schema::{self, FieldParser, Kind},
};
use clap::{
    Arg, ArgAction, ArgGroup, ArgMatches, Command, builder::ValueParser, error::ErrorKind,
    parser::ValueSource,
};
use operation_contract::SchemaValidator;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

pub(crate) struct Tool {
    pub command: Command,
    pub actions: BTreeMap<String, Operation>,
    pub flat: Option<Operation>,
    pub after_help: Option<String>,
}

pub(crate) struct Operation {
    canonical: String,
    fields: Vec<Field>,
    validator: SchemaValidator,
}

struct Field {
    name: String,
    id: String,
    file_id: Option<String>,
    flag: bool,
    default: Option<Value>,
}

struct Binding {
    group: String,
    value: String,
    file: String,
}

impl Binding {
    fn new(index: usize, field: &str) -> Self {
        Self {
            group: format!("__operation_contract_field_{index}"),
            value: field.into(),
            file: format!("__operation_contract_file_{index}"),
        }
    }
}

impl Operation {
    pub fn build(record: &Value, name: &str) -> Result<(Self, Command, Option<String>), Error> {
        let canonical = record
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::new("projected operation has no canonical name"))?
            .to_owned();
        let root = record
            .get("inputSchema")
            .ok_or_else(|| Error::new("projected operation has no input schema"))?;
        let properties = schema::properties(root)?;
        let names: BTreeSet<_> = properties.fields.keys().cloned().collect();
        let metadata = Presentation::read(record.get("cli"), &names)?;
        if names.iter().any(|field| {
            field.starts_with("__operation_contract_")
                || matches!(field.as_str(), "help" | "version")
        }) {
            return Err(Error::new(
                "projected CLI fields use a reserved argument ID",
            ));
        }
        let bindings: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(index, field)| (field.clone(), Binding::new(index, field)))
            .collect();
        let mut command = Command::new(name.to_owned());
        if let Some(description) = record
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            command = command.about(description.to_owned());
        }
        let mut used_longs = BTreeSet::new();
        let mut fields = Vec::with_capacity(names.len());
        for (field, schema) in &properties.fields {
            let presentation = metadata.arguments.get(field);
            let binding = &bindings[field];
            let long = presentation
                .and_then(|value| value.long.clone())
                .unwrap_or_else(|| field.replace('_', "-"));
            check_long(&long)?;
            if !used_longs.insert(long.clone()) {
                return Err(Error::new(format!("duplicate CLI long name --{long}")));
            }
            let parser = FieldParser::new(
                schema,
                root,
                presentation.and_then(|value| value.values.clone()),
            )
            .map_err(|error| error.context(field))?;
            let default = schema::annotation(schema, root, "default")?.cloned();
            if default
                .as_ref()
                .is_some_and(|value| !parser.validate(value))
            {
                return Err(Error::new(format!("invalid CLI default for {field}")));
            }
            let flag = parser.kind == Kind::Boolean
                && default != Some(Value::Bool(true))
                && parser.validate(&Value::Bool(true));
            let mut argument = Arg::new(binding.value.clone()).long(long.clone());
            let help = presentation
                .and_then(|value| value.help.clone())
                .or_else(|| {
                    schema::annotation(schema, root, "description")
                        .ok()
                        .flatten()
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            if let Some(help) = help {
                argument = argument.help(help);
            }
            if flag {
                argument = argument.action(ArgAction::SetTrue);
            } else {
                argument = argument
                    .action(ArgAction::Set)
                    .value_parser(ValueParser::new(parser.clone()))
                    .value_name(match parser.kind {
                        Kind::Json => "JSON",
                        Kind::Integer => "INTEGER",
                        Kind::Number => "NUMBER",
                        Kind::Boolean => "BOOL",
                        Kind::String => "VALUE",
                    });
                if parser.kind != Kind::String {
                    argument = argument.allow_negative_numbers(true);
                }
            }
            if let Some(value) = &default {
                argument = argument.default_value(match value {
                    Value::String(value) if parser.kind == Kind::String => value.clone(),
                    _ => value.to_string(),
                });
            }
            let file = presentation.and_then(|value| value.json_file.as_ref());
            if file.is_some() && parser.kind != Kind::Json {
                return Err(Error::new(format!(
                    "JSON-file alternatives require a JSON-shaped field: {field}"
                )));
            }
            let mut group = ArgGroup::new(binding.group.clone())
                .arg(binding.value.clone())
                .multiple(false);
            let required = properties.required.contains(field)
                || metadata.required.iter().any(|value| value == field);
            if required && metadata.required_unless.contains_key(field) {
                return Err(Error::new(format!(
                    "CLI required_unless conflicts with a required schema field: {field}"
                )));
            }
            group = group.required(required);
            if let Some(unless) = metadata.required_unless.get(field) {
                let mut alternatives: Vec<_> = unless
                    .iter()
                    .map(|field| bindings[field].group.clone())
                    .collect();
                if file.is_some() {
                    alternatives.push(binding.file.clone());
                }
                argument = argument.required_unless_present_any(alternatives);
            }
            for conflict in &metadata.conflicts {
                if conflict.contains(field) {
                    for other in conflict.iter().filter(|other| *other != field) {
                        if required
                            && (properties.required.contains(other)
                                || metadata.required.contains(other))
                        {
                            return Err(Error::new("conflicting required CLI fields"));
                        }
                        group = group.conflicts_with(bindings[other].group.clone());
                    }
                }
            }
            if let Some(file) = file {
                check_long(&file.long)?;
                if !used_longs.insert(file.long.clone()) {
                    return Err(Error::new(format!(
                        "duplicate CLI long name --{}",
                        file.long
                    )));
                }
                let mut file_argument = Arg::new(binding.file.clone())
                    .long(file.long.clone())
                    .value_name("PATH")
                    .action(ArgAction::Set)
                    .value_parser(clap::value_parser!(PathBuf));
                if let Some(help) = &file.help {
                    file_argument = file_argument.help(help.clone());
                }
                command = command.arg(file_argument);
                group = group.arg(binding.file.clone());
            }
            command = command.arg(argument).group(group);
            fields.push(Field {
                name: field.clone(),
                id: binding.value.clone(),
                file_id: file.map(|_| binding.file.clone()),
                flag,
                default,
            });
        }
        let validator = SchemaValidator::new(root)
            .map_err(|_| Error::new("could not compile CLI request schema"))?;
        let operation = Self {
            canonical,
            fields,
            validator,
        };
        Ok((operation, command, metadata.after_help))
    }

    fn parse(
        &self,
        tool: &str,
        action: Option<&str>,
        matches: &ArgMatches,
    ) -> Result<Invocation, clap::Error> {
        let mut arguments = Map::new();
        let mut json_files = Vec::new();
        for field in &self.fields {
            if let Some(file_id) = &field.file_id {
                if let Some(path) = matches
                    .try_get_one::<PathBuf>(file_id)
                    .map_err(|_| invalid_matches())?
                {
                    json_files.push((field.name.clone(), path.clone()));
                    continue;
                }
            }
            if field.flag {
                let value = matches
                    .try_get_one::<bool>(&field.id)
                    .map_err(|_| invalid_matches())?
                    .ok_or_else(invalid_matches)?;
                if matches.value_source(&field.id) == Some(ValueSource::CommandLine) {
                    arguments.insert(field.name.clone(), Value::Bool(*value));
                } else if let Some(default) = &field.default {
                    arguments.insert(field.name.clone(), default.clone());
                }
            } else if let Some(value) = matches
                .try_get_one::<Value>(&field.id)
                .map_err(|_| invalid_matches())?
            {
                arguments.insert(field.name.clone(), value.clone());
            }
        }
        let mut arguments = Value::Object(arguments);
        // A pending file has no value to validate yet. The application completes
        // the object and calls Registry::prepare under its own I/O policy.
        if json_files.is_empty() && !self.validator.is_valid(&arguments) {
            return Err(clap::Error::raw(
                ErrorKind::ValueValidation,
                "Arguments do not satisfy the projected operation schema.\n",
            ));
        }
        if let Some(action) = action {
            arguments
                .as_object_mut()
                .expect("object arguments")
                .insert("action".into(), Value::String(action.into()));
        }
        Ok(Invocation {
            operation: self.canonical.clone(),
            tool: tool.into(),
            arguments,
            json_files,
        })
    }
}

pub(crate) fn invalid_matches() -> clap::Error {
    clap::Error::raw(
        ErrorKind::InvalidSubcommand,
        "Matches do not select a generated CLI operation.\n",
    )
}

impl Tool {
    pub fn parse(&self, name: &str, matches: &ArgMatches) -> Result<Invocation, clap::Error> {
        if let Some(operation) = &self.flat {
            return operation.parse(name, None, matches);
        }
        let (action, matches) = matches.subcommand().ok_or_else(invalid_matches)?;
        self.actions
            .get(action)
            .ok_or_else(invalid_matches)?
            .parse(name, Some(action), matches)
    }
}
