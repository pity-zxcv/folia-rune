use serde_json::Value;

fn write_number(number: &serde_json::Number, out: &mut String) {
    if let Some(value) = number.as_i64() {
        out.push_str(&value.to_string());
    } else if let Some(value) = number.as_u64() {
        out.push_str(&value.to_string());
    } else if let Some(value) = number.as_f64() {
        if !value.is_finite() || value == 0.0 {
            // JSON.stringify writes both NaN/Infinity as null and both zero signs as 0.
            if value == 0.0 {
                out.push('0');
            } else {
                out.push_str("null");
            }
        } else {
            out.push_str(&value.to_string());
        }
    } else {
        out.push_str("null");
    }
}

fn write_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Number(number) => write_number(number, out),
        Value::String(value) => out.push_str(&serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())),
        Value::Array(values) => {
            out.push('[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(values) => {
            out.push('{');
            for (index, (key, item)) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_owned()));
                out.push(':');
                write_value(item, out);
            }
            out.push('}');
        }
    }
}

/// JSON.stringify-compatible serialization for the JSON values used by the appearance wire format.
///
/// `serde_json`'s object order is insertion order in this crate (`preserve_order`), but its native
/// serializer writes integral `f64` values with a trailing `.0`; JavaScript does not. This writer is
/// therefore part of the wire contract rather than a cosmetic layer.
pub fn stringify_js_json(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, &mut out);
    out
}
