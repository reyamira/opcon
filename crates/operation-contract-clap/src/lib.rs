#![doc = include_str!("../README.md")]

mod command;
mod metadata;
mod schema;

use command::{Operation, Tool, invalid_matches};
use operation_contract::{Registry, Surface};
use serde_json::Value;
use std::{collections::BTreeMap, fmt, path::PathBuf};

/// A request in the public CLI projection, not a prepared or authorized call.
#[derive(Clone, Debug, PartialEq)]
pub struct Invocation {
    /// Canonical operation identity, for application-owned policy and presentation.
    pub operation: String,
    /// Public projected tool name, used with `Registry::prepare`.
    pub tool: String,
    /// External field names, including the public discriminator for grouped actions.
    pub arguments: Value,
    /// Unread JSON inputs, keyed by their external projected field names.
    pub json_files: Vec<(String, PathBuf)>,
}

/// Invalid or unsupported CLI definitions. Submitted input uses `clap::Error` instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub(crate) fn context(self, context: &str) -> Self {
        Self(format!("{context}: {}", self.0))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

/// Owned Clap commands compiled only from `Surface::Cli` registry projections.
///
/// Command construction and parsing perform no file I/O or runtime dispatch.
/// Applications may add context arguments and unrelated subcommands to returned commands.
pub struct Cli {
    tools: BTreeMap<String, Tool>,
}

impl Cli {
    pub fn new(registry: &Registry) -> Result<Cli, Error> {
        Self::from_metadata(
            registry.operations(Surface::Cli),
            registry.tools(Surface::Cli),
        )
    }

    /// Compile the exact operations and tools emitted by a registry's CLI surface.
    ///
    /// Applications can embed build-time metadata to avoid constructing the full
    /// dispatch registry at startup. Schema and presentation checks are unchanged.
    pub fn from_metadata(operations: Value, tools: Value) -> Result<Cli, Error> {
        let records = operations;
        let descriptions: BTreeMap<_, _> = tools
            .as_array()
            .ok_or_else(|| Error::new("registry tools are not an array"))?
            .iter()
            .filter_map(|tool| {
                Some((
                    tool.get("name")?.as_str()?.to_owned(),
                    tool.get("description")?.as_str()?.to_owned(),
                ))
            })
            .collect();
        let mut tools: BTreeMap<String, Tool> = BTreeMap::new();
        for record in records
            .as_array()
            .ok_or_else(|| Error::new("registry operations are not an array"))?
        {
            let name = record
                .get("tool")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::new("projection has no tool name"))?;
            let action = record.get("action").and_then(Value::as_str);
            if name == "help" || action == Some("help") {
                return Err(Error::new("help is reserved for Clap help discovery"));
            }
            let (operation, command, after_help) = Operation::build(record, action.unwrap_or(name))
                .map_err(|error| error.context(name))?;
            let tool = tools.entry(name.into()).or_insert_with(|| Tool {
                command: clap::Command::new(name.to_owned())
                    .about(descriptions.get(name).cloned().unwrap_or_default()),
                actions: BTreeMap::new(),
                flat: None,
                after_help: None,
            });
            if let Some(help) = after_help {
                if tool
                    .after_help
                    .as_ref()
                    .is_some_and(|existing| existing != &help)
                {
                    return Err(Error::new(format!(
                        "grouped CLI actions disagree on after_help: {name}"
                    )));
                }
                tool.after_help = Some(help);
            }
            if let Some(action) = action {
                if tool.flat.is_some() || tool.actions.insert(action.into(), operation).is_some() {
                    return Err(Error::new(format!("conflicting CLI routes for {name}")));
                }
                tool.command = tool
                    .command
                    .clone()
                    .subcommand_required(true)
                    .arg_required_else_help(true)
                    .subcommand(command);
            } else {
                if tool.flat.is_some() || !tool.actions.is_empty() {
                    return Err(Error::new(format!("conflicting CLI routes for {name}")));
                }
                tool.command = command;
                tool.flat = Some(operation);
            }
        }
        for tool in tools.values_mut() {
            if let Some(help) = &tool.after_help {
                tool.command = tool.command.clone().after_help(help.clone());
            }
        }
        Ok(Cli { tools })
    }

    /// Fresh command builders for insertion in an application's root command.
    pub fn commands(&self) -> Vec<clap::Command> {
        self.tools
            .values()
            .map(|tool| tool.command.clone())
            .collect()
    }

    pub fn contains_tool(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    /// Read root matches, ignoring application-owned context arguments.
    ///
    /// Complete `json_files` under application policy before calling the registry.
    pub fn parse(&self, matches: &clap::ArgMatches) -> Result<Invocation, clap::Error> {
        let (name, matches) = matches.subcommand().ok_or_else(invalid_matches)?;
        self.tools
            .get(name)
            .ok_or_else(invalid_matches)?
            .parse(name, matches)
    }
}
