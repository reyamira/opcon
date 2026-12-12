//! Emit a strict TypeScript type check against actual generated aliases.
//! This example does not invoke a compiler or require Node in Rust tests.
use operation_contract::{TypeScript, typescript_binding};
use serde_json::json;

fn main() -> Result<(), operation_contract::ContractError> {
    let schema = json!({
        "type":"object",
        "properties":{
            "value":{
                "type":"object",
                "properties":{
                    "pages":{
                        "type":"array",
                        "items":{
                            "type":"object",
                            "properties":{"title":{"type":"string"}},
                            "required":["title"]
                        }
                    },
                    "optional":{"type":"string"}
                },
                "required":["pages"]
            }
        },
        "required":["value"]
    });
    print!("{}", TypeScript::new().finish()?);
    print!("{}", typescript_binding("Inventory", &schema)?);
    print!(
        "{}",
        r#"
type Assert<T extends true> = T;
type Assignable<A, B> = [A] extends [B] ? true : false;
type Not<T extends boolean> = T extends true ? false : true;
type NestedOpenInventory = Assert<Assignable<Inventory, JsonValue>>;
type ObjectOmission = Assert<Assignable<{ nested: { omitted: undefined } }, JsonValue>>;
type ArrayObjectOmission = Assert<Assignable<{ optional?: string }[], JsonValue>>;
type RootUndefinedRefusal = Assert<Not<Assignable<undefined, JsonValue>>>;
type ArrayUndefinedRefusal = Assert<Not<Assignable<undefined[], JsonValue>>>;
type MixedArrayUndefinedRefusal = Assert<Not<Assignable<(string | undefined)[], JsonValue>>>;
type NestedArrayUndefinedRefusal = Assert<Not<Assignable<{ values: undefined[] }, JsonValue>>>;
const inventory: Inventory = { value: { pages: [{ title: "Page", omitted: undefined }] } };
const wire: JsonValue = inventory;
void wire;
"#
    );
    Ok(())
}
