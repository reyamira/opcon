use opcon::{Exposure, Operation, Registry, Surface};
use serde_json::{Value, json};

fn operation(exposure: Exposure) -> Operation {
    Operation::new(
        "record",
        "Record",
        json!({
            "name":"record", "description":"Record an amount.", "readOnly":false,
            "examples":[{"amount":2,"tenant":7,"optional":"private"}],
            "inputSchema": {
                "type":"object", "properties":{
                    "amount":{"type":"integer","minimum":0},
                    "tenant":{"type":"integer","minimum":1},
                    "optional":{"type":"string"}
                }, "required":["amount","tenant"], "additionalProperties":false
            }
        }),
        Value::Bool(true),
        vec![exposure],
    )
}
fn exposed() -> Exposure {
    Exposure::new(Surface::Mcp, "ledger")
        .action("record")
        .fixed("tenant", json!(7))
        .fields(["amount"])
}

#[test]
fn invalid_bindings_and_collisions_fail_during_construction() {
    let unbound = Exposure::new(Surface::Mcp, "ledger").fields(["amount"]);
    assert!(Registry::new(vec![operation(unbound)]).is_err());
    let invalid_fixed = exposed().fixed("tenant", json!(0));
    assert!(Registry::new(vec![operation(invalid_fixed)]).is_err());
    let bad_rename = exposed().rename("total", "missing");
    assert!(Registry::new(vec![operation(bad_rename)]).is_err());
    let collision = exposed().rename("optional", "amount");
    assert!(Registry::new(vec![operation(collision)]).is_err());
    let mut second = operation(exposed());
    second.name = "other".into();
    second.variant = "Other".into();
    second.definition["name"] = json!("other");
    assert!(Registry::new(vec![operation(exposed()), second]).is_err());
}

#[test]
fn hidden_required_defaults_inject_only_after_external_validation() {
    let exposure = Exposure::new(Surface::Repl, "ledger")
        .default("tenant", json!(7))
        .fields(["amount"]);
    let registry = Registry::new(vec![operation(exposure)]).unwrap();
    let call = registry
        .prepare(Surface::Repl, "ledger", json!({"amount":2}))
        .unwrap();
    assert_eq!(call.request, json!({"amount":2,"tenant":7}));
    let error = registry
        .prepare(
            Surface::Repl,
            "ledger",
            json!({"amount":2,"tenant":"PRIVATE-INPUT"}),
        )
        .unwrap_err();
    assert!(!error.to_string().contains("PRIVATE-INPUT"));
    assert!(
        registry
            .prepare(Surface::Repl, "ledger", json!({"amount":null}))
            .is_err()
    );
    assert!(
        registry
            .prepare(Surface::Repl, "ledger", json!({}))
            .is_err()
    );
}

#[test]
fn fingerprint_covers_fixed_bindings_and_discovery_projects_examples() {
    let first = Registry::new(vec![operation(exposed())]).unwrap();
    let second = Registry::new(vec![operation(exposed().fixed("tenant", json!(8)))]).unwrap();
    assert_ne!(
        first.fingerprint(Surface::Mcp),
        second.fingerprint(Surface::Mcp)
    );
    let metadata = first.operations(Surface::Mcp);
    assert_eq!(
        metadata[0]["examples"],
        json!([{"action":"record","amount":2}])
    );
    assert!(
        first
            .prepare(
                Surface::Mcp,
                "ledger",
                json!({"action":"record","amount":2,"tenant":7})
            )
            .is_err()
    );
    let call = first
        .prepare(
            Surface::Mcp,
            "ledger",
            json!({"action":"record","amount":2}),
        )
        .unwrap();
    assert_eq!(call.request["tenant"], 7);
    let manifest = first.manifest(Surface::Mcp);
    let stored = serde_json::to_string(&manifest).unwrap();
    let identity: opcon::ContractIdentity = serde_json::from_str(&stored).unwrap();
    assert_eq!(identity, first.identity(Surface::Mcp));
    assert_eq!(identity.fingerprint, first.fingerprint(Surface::Mcp));
    assert_eq!(
        serde_json::from_str::<opcon::Manifest>(&stored).unwrap(),
        manifest
    );
}

#[test]
fn recursion_keeps_nested_fields_canonical_when_root_is_projected() {
    let schema = json!({"type":"object", "properties": {
        "amount":{"type":"integer"}, "tenant":{"type":"integer"},
        "child":{"$ref":"#"}
    }, "required":["amount","tenant"], "additionalProperties":false});
    let definition = json!({"name":"tree", "inputSchema":schema});
    let exposure = Exposure::new(Surface::Mcp, "tree")
        .action("write")
        .fixed("tenant", json!(7))
        .rename("total", "amount");
    let registry = Registry::new(vec![Operation::new(
        "tree",
        "Tree",
        definition,
        Value::Bool(true),
        vec![exposure],
    )])
    .unwrap();
    let valid = json!({"action":"write", "total":1, "child":{"amount":2,"tenant":8}});
    let call = registry.prepare(Surface::Mcp, "tree", valid).unwrap();
    assert_eq!(
        call.request,
        json!({"amount":1,"tenant":7,"child":{"amount":2,"tenant":8}})
    );
    assert!(
        registry
            .prepare(
                Surface::Mcp,
                "tree",
                json!({"action":"write","total":1,"child":{"total":2}})
            )
            .is_err()
    );
}

#[test]
fn canonical_action_field_uses_a_distinct_external_name() {
    let definition = json!({"name":"launch", "inputSchema":{
        "type":"object", "properties":{"action":{"type":"string"}},
        "required":["action"], "additionalProperties":false
    }});
    let exposure = Exposure::new(Surface::Javascript, "applications")
        .action("launch")
        .rename("desktop_action", "action");
    let registry = Registry::new(vec![Operation::new(
        "launch",
        "Launch",
        definition,
        Value::Bool(true),
        vec![exposure],
    )])
    .unwrap();
    let call = registry
        .prepare(
            Surface::Javascript,
            "applications",
            json!({"action":"launch", "desktop_action":"new-window"}),
        )
        .unwrap();
    assert_eq!(call.request, json!({"action":"new-window"}));
    assert!(
        registry
            .prepare(
                Surface::Javascript,
                "applications",
                json!({"action":"launch"})
            )
            .is_err()
    );
    let tools = registry.tools(Surface::Javascript);
    let public_schema = opcon::SchemaValidator::new(&tools[0]["inputSchema"]).unwrap();
    assert!(public_schema.is_valid(&json!({"action":"launch", "desktop_action":"new-window"})));
    assert!(!public_schema.is_valid(&json!({"action":"launch"})));
}

#[test]
fn flat_tagged_enum_tools_advertise_object_arguments_and_preserve_actions() {
    #[derive(Debug, PartialEq, serde::Deserialize, schemars::JsonSchema)]
    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
    enum Lookup {
        List {},
        Inspect { id: u32 },
    }

    let schema = serde_json::to_value(schemars::schema_for!(Lookup)).unwrap();
    let registry = Registry::new(vec![Operation::new(
        "lookup",
        "Lookup",
        json!({"name":"lookup", "inputSchema":schema}),
        Value::Bool(true),
        vec![Exposure::new(Surface::Mcp, "lookup")],
    )])
    .unwrap();
    let tools = registry.tools(Surface::Mcp);
    assert_eq!(tools[0]["inputSchema"]["type"], "object");
    assert_eq!(
        registry.definition("lookup").unwrap()["inputSchema"],
        schema
    );
    assert_eq!(registry.operations(Surface::Mcp)[0]["inputSchema"], schema);
    let advertised = opcon::SchemaValidator::new(&tools[0]["inputSchema"]).unwrap();
    for (arguments, expected) in [
        (json!({"action":"list"}), Lookup::List {}),
        (
            json!({"action":"inspect","id":7}),
            Lookup::Inspect { id: 7 },
        ),
    ] {
        assert!(advertised.is_valid(&arguments));
        let call = registry.prepare(Surface::Mcp, "lookup", arguments).unwrap();
        assert_eq!(
            serde_json::from_value::<Lookup>(call.request).unwrap(),
            expected
        );
    }
    for arguments in [
        json!({}),
        json!({"action":"unknown"}),
        json!({"action":"inspect"}),
        json!({"action":"inspect","id":"7"}),
        json!({"action":"list","id":7}),
        json!(null),
        json!("list"),
        json!([{"action":"list"}]),
    ] {
        assert!(!advertised.is_valid(&arguments));
        assert!(registry.prepare(Surface::Mcp, "lookup", arguments).is_err());
    }
}

#[test]
fn tool_envelopes_intersect_object_type_without_changing_canonical_schemas() {
    for schema in [
        json!(true),
        json!(false),
        json!({"type":"string"}),
        json!({"type":["object","null"], "allOf":[{"maxProperties":0}]}),
        json!({
            "$ref":"#/$defs/node",
            "$defs":{"node":{"anyOf":[
                {"type":"null"},
                {"type":"object", "properties":{"child":{"$ref":"#"}}, "additionalProperties":false}
            ]}}
        }),
    ] {
        let registry = Registry::new(vec![Operation::new(
            "value",
            "Value",
            json!({"name":"value", "inputSchema":schema}),
            Value::Bool(true),
            vec![Exposure::new(Surface::Mcp, "value")],
        )])
        .unwrap();
        let canonical = opcon::SchemaValidator::new(&schema).unwrap();
        let tools = registry.tools(Surface::Mcp);
        assert_eq!(tools[0]["inputSchema"]["type"], "object");
        assert_eq!(registry.definition("value").unwrap()["inputSchema"], schema);
        let advertised = opcon::SchemaValidator::new(&tools[0]["inputSchema"]).unwrap();
        for arguments in [
            json!(null),
            json!(false),
            json!(1),
            json!("text"),
            json!([]),
            json!({}),
            json!({"unexpected":true}),
            json!({"child":null}),
            json!({"child":{"child":null}}),
        ] {
            let valid = canonical.is_valid(&arguments);
            assert_eq!(
                registry.validate_canonical("value", &arguments).is_ok(),
                valid
            );
            let valid_tool = arguments.is_object() && valid;
            assert_eq!(advertised.is_valid(&arguments), valid_tool);
            assert_eq!(
                registry.prepare(Surface::Mcp, "value", arguments).is_ok(),
                valid_tool
            );
        }
    }
}

#[test]
fn output_validation_selects_the_success_schema_and_redacts_nested_errors() {
    let mut record = operation(exposed());
    record.output_schema = json!({
        "type":"object",
        "properties":{"receipt":{"$ref":"#/$defs/receipt"}},
        "required":["receipt"],
        "additionalProperties":false,
        "$defs":{"receipt":{
            "type":"object",
            "properties":{
                "amount":{"type":"integer","minimum":0},
                "status":{"const":"PRIVATE-SCHEMA"}
            },
            "required":["amount","status"],
            "additionalProperties":false
        }}
    });
    let mut finished = operation(exposed());
    finished.name = "finished".into();
    finished.variant = "Finished".into();
    finished.definition["name"] = json!("finished");
    finished.output_schema = json!({"type":"null"});
    finished.exposures.clear();
    let registry = Registry::new(vec![record, finished]).unwrap();
    let receipt = json!({"receipt":{"amount":2,"status":"PRIVATE-SCHEMA"}});
    assert_eq!(registry.validate_output("record", &receipt), Ok(()));
    assert_eq!(registry.validate_output("finished", &Value::Null), Ok(()));
    assert_eq!(
        registry.validate_output("finished", &receipt),
        Err(opcon::ContractError::invalid_response())
    );
    for value in [
        json!({"receipt":{"amount":"PRIVATE-OUTPUT","status":"PRIVATE-SCHEMA"}}),
        json!({"receipt":{"amount":2,"status":"PRIVATE-OUTPUT"}}),
        json!({"receipt":{"amount":-1,"status":"PRIVATE-SCHEMA"}}),
        json!({"receipt":{"amount":2}}),
        json!({"receipt":{"amount":2,"status":"PRIVATE-SCHEMA","PRIVATE-FIELD":true}}),
        json!({"amount":2,"tenant":7}),
        Value::Null,
    ] {
        assert_eq!(
            registry.validate_output("record", &value),
            Err(opcon::ContractError::invalid_response())
        );
    }
}

#[test]
fn output_validation_rejects_unknown_names_and_tool_aliases() {
    let registry = Registry::new(vec![operation(exposed())]).unwrap();
    for name in ["PRIVATE-OPERATION", "ledger", "ledger.record", "Record"] {
        assert_eq!(
            registry.validate_output(name, &json!({"PRIVATE-OUTPUT":true})),
            Err(opcon::ContractError::invalid_response())
        );
    }
}

#[test]
fn open_output_accepts_null_and_other_json_values() {
    let registry = Registry::new(vec![operation(exposed())]).unwrap();
    for value in [
        Value::Null,
        json!(false),
        json!(2),
        json!("text"),
        json!([]),
        json!({"nested":[null, {"amount":"not an input"}]}),
    ] {
        assert_eq!(registry.validate_output("record", &value), Ok(()));
    }
}
