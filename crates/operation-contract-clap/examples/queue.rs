//! One job operation, projected as MCP metadata and a generated CLI.
//!
//! Enqueue a job:
//! cargo run -q -p operation-contract-clap --example queue -- jobs enqueue --title "Write release notes"
//!
//! Inspect the agent-facing tool definitions without dispatching:
//! cargo run -q -p operation-contract-clap --example queue -- --mcp-schema
//!
//! This example uses local tarpc Serve dispatch. It starts no server or transport.

use std::{error::Error, fmt};

use clap::{Arg, ArgAction, Command};
use operation_contract::{ContractError, Exposure, Surface};
use operation_contract_clap::Cli;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tarpc::server::Serve;
use ts_rs::TS;

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
#[serde(deny_unknown_fields)]
struct Enqueue {
    /// A short description of the work.
    #[schemars(length(min = 1))]
    title: String,
    /// Selected by the application, not by the public caller.
    queue: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
struct Enqueued {
    position: usize,
    queue: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, TS)]
struct Failure {
    code: String,
}

impl From<ContractError> for Failure {
    fn from(error: ContractError) -> Self {
        Self { code: error.code }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.code)
    }
}

impl Error for Failure {}

fn exposures(_: &str, _: &Value) -> Vec<Exposure> {
    [Surface::Mcp, Surface::Cli]
        .into_iter()
        .map(|surface| {
            Exposure::new(surface, "jobs")
                .action("enqueue")
                .fixed("queue", json!("tutorial"))
        })
        .collect()
}

#[operation_contract::service]
trait JobQueue {
    /// Add a job to the local queue.
    #[operation(exposures = exposures)]
    async fn enqueue(request: Enqueue) -> Result<Enqueued, Failure>;
}

#[derive(Default)]
struct LocalQueue(Vec<String>);

impl JobQueue for &mut LocalQueue {
    async fn enqueue(
        self,
        _: tarpc::context::Context,
        request: Enqueue,
    ) -> Result<Enqueued, Failure> {
        self.0.push(request.title);
        Ok(Enqueued {
            position: self.0.len(),
            queue: request.queue,
        })
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let registry = JobQueueContract::registry();
    let cli = Cli::new(registry)?;
    let matches = Command::new("queue")
        .about("Project one job operation as MCP metadata and a CLI")
        .arg_required_else_help(true)
        .args_conflicts_with_subcommands(true)
        .arg(
            Arg::new("mcp-schema")
                .long("mcp-schema")
                .help("Print MCP tool definitions without running a job")
                .action(ArgAction::SetTrue),
        )
        .subcommands(cli.commands())
        .get_matches();

    if matches.get_flag("mcp-schema") {
        println!(
            "{}",
            serde_json::to_string_pretty(&registry.tools(Surface::Mcp))?
        );
        return Ok(());
    }

    // Parse the root matches. The invocation still uses public field names.
    let invocation = cli.parse(&matches).unwrap_or_else(|error| error.exit());
    // This tutorial trusts its local caller. Real applications must authorize
    // invocation.operation for their caller before dispatch, independently of exposure.
    let request = JobQueueContract::prepare(Surface::Cli, &invocation.tool, invocation.arguments)?;

    // Preparation validates public inputs, inserts the fixed queue, validates the
    // canonical request, and decodes the actual generated tarpc request enum.
    let mut local = LocalQueue::default();
    let response = futures::executor::block_on(
        (&mut local)
            .serve()
            .serve(tarpc::context::current(), request),
    )?;
    let result = JobQueueContract::into_result(response)?;
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
