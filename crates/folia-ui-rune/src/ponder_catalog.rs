use serde_json::Value;

pub fn ponder_target_catalog()->Value{serde_json::from_str(include_str!("ponder_catalog.json")).expect("embedded ponder target catalog must be valid JSON")}
pub fn ponder_target_definitions()->Vec<Value>{ponder_target_catalog().get("targets").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().map(|row|row.get("definition").cloned().unwrap_or(Value::Null)).collect()}
pub fn ponder_target_definition(id:&str)->Value{ponder_target_definitions().into_iter().find(|definition|definition.get("id").and_then(Value::as_str)==Some(id)).unwrap_or(Value::Null)}
