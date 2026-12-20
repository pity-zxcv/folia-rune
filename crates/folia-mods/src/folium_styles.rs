use crate::folium_registry::FoliumRegistry;
use serde_json::Value;

pub const FOLIUM_STYLE_MAX_CSS_CHARS: usize = 64 * 1024;

pub fn validate_folium_style(def: &Value) -> Result<Value, String> {
    let Some(css) = def.get("css").and_then(Value::as_str) else {
        return Err("styles.register: css must be a string".to_owned());
    };
    if css.encode_utf16().count() > FOLIUM_STYLE_MAX_CSS_CHARS {
        return Err(format!("styles.register: css is limited to {FOLIUM_STYLE_MAX_CSS_CHARS} characters"));
    }
    Ok(def.clone())
}

pub fn folium_style_element_text(css: &str) -> String {
    format!("@layer folium-mods {{\n{css}\n}}")
}

/// Registry semantics with the style-element insertion/removal supplied by the host DOM/rendering layer.
pub fn create_folium_styles_registry_with(
    mut add_element: impl FnMut(&str, &str) + 'static,
    mut remove_element: impl FnMut(&str) + 'static,
) -> FoliumRegistry {
    FoliumRegistry::new(
        "styles",
        Some(Box::new(|def, _, _| validate_folium_style(def))),
        Some(Box::new(move |entry| {
            let css = entry.def.get("css").and_then(Value::as_str).unwrap_or_default();
            add_element(&entry.id, &folium_style_element_text(css));
            Ok(())
        })),
        Some(Box::new(move |entry| {
            remove_element(&entry.id);
            Ok(())
        })),
    )
}
