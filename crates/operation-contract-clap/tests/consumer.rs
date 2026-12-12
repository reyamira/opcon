use clap::{Arg, Command, error::ErrorKind};
use operation_contract::{Exposure, Operation, Registry, Surface};
use operation_contract_clap::Cli;
use serde_json::{Value, json};

fn operation(name: &str, schema: Value, cli: Value, exposures: Vec<Exposure>) -> Operation {
    Operation::new(
        name,
        format!("{name}Request"),
        json!({"name":name,"description":"Independent application operation.","inputSchema":schema,"cli":cli}),
        Value::Bool(true),
        exposures,
    )
}

fn registry() -> Registry {
    Registry::new(vec![
        operation("credit", json!({
            "type":"object", "properties":{
                "amount":{"type":"integer","minimum":0,"maximum":u64::MAX},
                "offset":{"type":"integer"}, "ratio":{"type":"number"},
                "label":{"type":"string","pattern":"^ok-","default":"ok-default"},
                "tenant":{"type":"integer","const":7},
                "mode":{"type":"string","enum":["fast","safe"],"default":"safe"}
            }, "required":["amount","tenant"], "additionalProperties":false
        }), json!({"after_help":"Application owns dispatch."}), vec![
            Exposure::new(Surface::Cli,"ledger").action("add").fixed("tenant",json!(7))
                .rename("total","amount").fields(["total","offset","ratio","label","mode"])
        ]),
        operation("paint", json!({
            "type":"object", "properties":{
                "view":{"$ref":"#/$defs/View"},
                "points":{"type":"array","items":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},"minItems":2,"maxItems":4},
                "duration_ms":{"type":"integer","minimum":0,"maximum":100},
                "step_ms":{"type":"integer","minimum":0,"maximum":100},
                "save_path":{"type":"string","minLength":1},
                "image":{"type":"boolean","default":true},
                "button":{"type":["string","integer"]}
            },"required":["view","points"],"additionalProperties":false,
            "$defs":{"View":{"type":"object","properties":{
                "epoch":{"type":"integer","minimum":1},
                "child":{"anyOf":[{"type":"null"},{"$ref":"#/$defs/View"}]}
            },"required":["epoch"],"additionalProperties":false}}
        }), json!({
            "required":["view"],"required_unless":{"save_path":["image"]},
            "conflicts":[["duration_ms","step_ms"]],
            "arguments":{
                "view":{"long":"view-json","json_file":{"long":"view"}},
                "button":{"values":["left","right"]}
            }
        }), vec![Exposure::new(Surface::Cli,"canvas").action("draw").default("image",json!(false))]),
        operation("hidden", json!({"type":"object","properties":{}}), json!({}),
            vec![Exposure::new(Surface::Rust,"hidden")]),
    ]).unwrap()
}

fn root(cli: &Cli) -> Command {
    Command::new("example").subcommands(
        cli.commands()
            .into_iter()
            .map(|command| command.arg(Arg::new("workspace").required(true))),
    )
}

#[test]
fn independent_consumer_keeps_projection_identity_and_full_width_numbers() {
    let registry = registry();
    let cli = Cli::new(&registry).unwrap();
    let matches = root(&cli)
        .try_get_matches_from([
            "example",
            "ledger",
            "private",
            "add",
            "--total",
            "18446744073709551615",
            "--offset",
            "-9223372036854775808",
            "--ratio",
            "-0.25",
        ])
        .unwrap();
    let invocation = cli.parse(&matches).unwrap();
    assert_eq!(invocation.operation, "credit");
    assert_eq!(invocation.tool, "ledger");
    assert_eq!(
        invocation.arguments,
        json!({
            "action":"add","total":u64::MAX,"offset":i64::MIN,"ratio":-0.25,
            "label":"ok-default","mode":"safe"
        })
    );
    let prepared = registry
        .prepare(Surface::Cli, &invocation.tool, invocation.arguments)
        .unwrap();
    assert_eq!(prepared.request["amount"].as_u64(), Some(u64::MAX));
    assert_eq!(prepared.request["tenant"], 7);
    assert!(!cli.contains_tool("hidden"));
    for extra in ["--tenant", "--amount", "--authority"] {
        let error = root(&cli)
            .try_get_matches_from([
                "example", "ledger", "private", "add", "--total", "1", extra, "7",
            ])
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    }
}

#[test]
fn invalid_scalars_and_schema_constraints_fail_before_preparation() {
    let cli = Cli::new(&registry()).unwrap();
    for (field, value) in [
        ("total", "18446744073709551616"),
        ("total", "-1"),
        ("total", "1.5"),
        ("offset", "-9223372036854775809"),
        ("label", "wrong"),
        ("mode", "other"),
        ("ratio", "NaN"),
        ("ratio", "1e999"),
        ("ratio", "1e-999"),
    ] {
        let flag = format!("--{field}");
        let mut args = vec!["example", "ledger", "private", "add"];
        if field != "total" {
            args.extend(["--total", "1"]);
        }
        args.extend([flag.as_str(), value]);
        assert!(
            root(&cli).try_get_matches_from(args).is_err(),
            "{field} accepted invalid value"
        );
    }
}

#[test]
fn grouped_file_sources_satisfy_requirements_without_reading_files() {
    let cli = Cli::new(&registry()).unwrap();
    let matches = root(&cli)
        .try_get_matches_from([
            "example",
            "canvas",
            "private",
            "draw",
            "--view",
            "/does/not/exist.view.json",
            "--points",
            "[[1,2],[3,4]]",
            "--image",
            "--button",
            "left",
        ])
        .unwrap();
    let invocation = cli.parse(&matches).unwrap();
    assert_eq!(
        invocation.json_files,
        vec![("view".into(), "/does/not/exist.view.json".into())]
    );
    assert_eq!(
        invocation.arguments,
        json!({"action":"draw","points":[[1,2],[3,4]],"image":true,"button":"left"})
    );
    for extra in [
        vec!["--view-json", "{\"epoch\":1}"],
        vec!["--duration-ms", "1", "--step-ms", "1"],
    ] {
        let mut args = vec![
            "example",
            "canvas",
            "private",
            "draw",
            "--view",
            "/unread.json",
            "--points",
            "[[1,2],[3,4]]",
            "--image",
        ];
        args.extend(extra);
        assert_eq!(
            root(&cli).try_get_matches_from(args).unwrap_err().kind(),
            ErrorKind::ArgumentConflict
        );
    }
    assert_eq!(
        root(&cli)
            .try_get_matches_from([
                "example",
                "canvas",
                "private",
                "draw",
                "--view",
                "/unread.json",
                "--points",
                "[[1,2],[3,4]]",
            ])
            .unwrap_err()
            .kind(),
        ErrorKind::MissingRequiredArgument
    );
}

#[test]
fn inline_json_keeps_local_recursive_definitions_and_tuple_constraints() {
    let registry = registry();
    let cli = Cli::new(&registry).unwrap();
    let prefix = [
        "example",
        "canvas",
        "private",
        "draw",
        "--image",
        "--points",
        "[[1,2],[3,4]]",
    ];
    let valid = "{\"epoch\":18446744073709551615,\"child\":{\"epoch\":2,\"child\":null}}";
    let matches = root(&cli)
        .try_get_matches_from(prefix.into_iter().chain(["--view-json", valid]))
        .unwrap();
    let invocation = cli.parse(&matches).unwrap();
    assert_eq!(
        invocation.arguments["view"]["epoch"].as_u64(),
        Some(u64::MAX)
    );
    registry
        .prepare(Surface::Cli, &invocation.tool, invocation.arguments)
        .unwrap();
    for view in [
        "{\"epoch\":0}",
        "{\"epoch\":1,\"child\":{\"epoch\":0}}",
        "null",
    ] {
        assert!(
            root(&cli)
                .try_get_matches_from(prefix.into_iter().chain(["--view-json", view]))
                .is_err()
        );
    }
    assert!(
        root(&cli)
            .try_get_matches_from([
                "example",
                "canvas",
                "private",
                "draw",
                "--image",
                "--view-json",
                "{\"epoch\":1}",
                "--points",
                "[[1,2,3],[4,5]]",
            ])
            .is_err()
    );
}

#[test]
fn invalid_metadata_and_unsupported_shapes_fail_at_construction() {
    let schema =
        json!({"type":"object","properties":{"one":{"type":"string"},"two":{"type":"string"}}});
    for metadata in [
        json!({"arguments":{"missing":{"long":"missing"}}}),
        json!({"arguments":{"one":{"long":"same"},"two":{"long":"same"}}}),
        json!({"arguments":{"one":{"json_file":{"long":"file"}}}}),
        json!({"required_unless":{"one":["missing"]}}),
        json!({"conflicts":[["one","one"]]}),
        json!({"arguments":{"one":{"values":["ok","ok"]}}}),
        json!({"arguments":{"one":{"long":"help"}}}),
    ] {
        let registry = Registry::new(vec![operation(
            "bad",
            schema.clone(),
            metadata,
            vec![Exposure::new(Surface::Cli, "bad")],
        )])
        .unwrap();
        assert!(Cli::new(&registry).is_err());
    }
    let registry = Registry::new(vec![operation(
        "open",
        json!({"type":"object","properties":{"anything":true}}),
        json!({}),
        vec![Exposure::new(Surface::Cli, "open")],
    )])
    .unwrap();
    assert!(Cli::new(&registry).is_err());
    let mut first = operation(
        "first",
        schema.clone(),
        json!({"after_help":"one"}),
        vec![Exposure::new(Surface::Cli, "group").action("one")],
    );
    let second = operation(
        "second",
        schema,
        json!({"after_help":"two"}),
        vec![Exposure::new(Surface::Cli, "group").action("two")],
    );
    let registry = Registry::new(vec![first, second]).unwrap();
    assert!(Cli::new(&registry).is_err());
    first = operation(
        "unused",
        json!({"type":"object","properties":{"anything":true}}),
        json!({"bad":"metadata"}),
        vec![Exposure::new(Surface::Rust, "unused")],
    );
    assert!(Cli::new(&Registry::new(vec![first]).unwrap()).is_ok());
}
