use clap::{Command, error::ErrorKind};
use operation_contract::{Exposure, Operation, Registry, Surface};
use operation_contract_clap::Cli;
use serde_json::{Value, json};

#[test]
fn grouped_relationships_count_file_sources_as_their_logical_field() {
    let registry = Registry::new(vec![Operation::new(
        "submit",
        "Submit",
        json!({
            "name":"submit", "inputSchema":{
                "type":"object", "properties":{
                    "payload":{"type":"object"}, "fallback":{"type":"object"},
                    "extra":{"type":"string"}
                }, "additionalProperties":false
            },
            "cli":{
                "required_unless":{"payload":["fallback"]},
                "conflicts":[["payload","extra"]],
                "arguments":{
                    "payload":{"long":"payload-json","json_file":{"long":"payload"}},
                    "fallback":{"long":"fallback-json","json_file":{"long":"fallback"}}
                }
            }
        }),
        Value::Bool(true),
        vec![Exposure::new(Surface::Cli, "queue").action("submit")],
    )])
    .unwrap();
    let cli = Cli::new(&registry).unwrap();
    let command = || Command::new("example").subcommands(cli.commands());
    for source in ["payload", "fallback"] {
        let flag = format!("--{source}");
        let matches = command()
            .try_get_matches_from(["example", "queue", "submit", flag.as_str(), "/unread.json"])
            .unwrap();
        let invocation = cli.parse(&matches).unwrap();
        assert_eq!(
            invocation.json_files,
            vec![(source.into(), "/unread.json".into())]
        );
        assert_eq!(invocation.arguments, json!({"action":"submit"}));
    }
    assert_eq!(
        command()
            .try_get_matches_from(["example", "queue", "submit"])
            .unwrap_err()
            .kind(),
        ErrorKind::MissingRequiredArgument
    );
    assert_eq!(
        command()
            .try_get_matches_from([
                "example",
                "queue",
                "submit",
                "--payload",
                "/unread.json",
                "--extra",
                "value",
            ])
            .unwrap_err()
            .kind(),
        ErrorKind::ArgumentConflict
    );
}
