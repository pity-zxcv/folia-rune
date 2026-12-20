// crates/folia-omni/src/providers/ytm/web_saves.rs
// Reads and writes of the account's library saves — upstream `webSaves.cjs` and the button
// helpers of `tiles.cjs` in Rust. Whether the account has saved a page's list (an album, or
// a playlist that is somebody else's) is read off the page header's save button; saving it or
// taking it out sends the like that button would send.

use serde_json::Value;

// The save buttons of a list's page: among the buttons of the page's header, a toggle whose
// press sends a like of a list. The header's other toggle opens its description out and sends
// nothing. The page of the liked-music list has no such button, and neither has the page an
// album's list is given (`VL` + the list's id): an album's button is on the album's own page.
fn save_buttons_of(data: &Value) -> Vec<&Value> {
    fn visit<'a>(value: &'a Value, buttons: &mut Vec<&'a Value>) {
        match value {
            Value::Array(list) => list.iter().for_each(|child| visit(child, buttons)),
            Value::Object(map) => {
                for (key, child) in map {
                    if key != "musicResponsiveHeaderRenderer" {
                        visit(child, buttons);
                        continue;
                    }
                    if let Some(items) = child.get("buttons").and_then(Value::as_array) {
                        for item in items {
                            let button = item.get("toggleButtonRenderer").unwrap_or(&Value::Null);
                            let list = like_in(button.get("defaultServiceEndpoint").unwrap_or(&Value::Null), "LIKE")
                                .and_then(|like| like.pointer("/target/playlistId"))
                                .and_then(Value::as_str);
                            if button.get("isToggled").is_some_and(Value::is_boolean) && list.is_some_and(|list| !list.is_empty()) {
                                buttons.push(button);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut buttons = Vec::new();
    visit(data, &mut buttons);
    buttons
}

// The like with this status in a button's command, which may be wrapped — upstream `likeIn`:
// `unauthenticatedCommand` is never entered.
fn like_in<'a>(command: &'a Value, status: &str) -> Option<&'a Value> {
    // Upstream recurses with Object.entries, which walks an array's entries exactly as an
    // object's: a like wrapped in a list of commands is found the same.
    if command.pointer("/likeEndpoint/status").and_then(Value::as_str) == Some(status) {
        return command.get("likeEndpoint");
    }
    let children: Vec<&Value> = match command {
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| key.as_str() != "unauthenticatedCommand")
            .map(|(_, child)| child)
            .collect(),
        Value::Array(list) => list.iter().collect(),
        _ => return None,
    };
    for child in children {
        if let Some(found) = like_in(child, status) {
            return Some(found);
        }
    }
    None
}

/// Whether the account has saved the page's list — upstream `savedStateOn`: `None` when the
/// page has no such button, or several that do not agree.
pub fn saved_state_of(data: &Value) -> Option<bool> {
    let buttons = save_buttons_of(data);
    let unique: std::collections::HashSet<bool> = buttons.iter().filter_map(|button| button.get("isToggled").and_then(Value::as_bool)).collect();
    if unique.len() == 1 { unique.into_iter().next() } else { None }
}

pub struct SaveCommand {
    pub playlist_id: String,
    pub params: Option<String>,
}

/// What the page's save button would send to save the list (`saved`) or to take it out —
/// upstream `saveCommandOn`: `None` where the button names no like for that, and where the
/// page has several save buttons that name different lists.
pub fn save_command_of(data: &Value, saved: bool) -> Option<SaveCommand> {
    let buttons = save_buttons_of(data);
    let status = if saved { "LIKE" } else { "INDIFFERENT" };
    let likes: Vec<Option<&Value>> = buttons
        .iter()
        .map(|button| {
            let endpoint = if saved { "defaultServiceEndpoint" } else { "toggledServiceEndpoint" };
            like_in(button.get(endpoint).unwrap_or(&Value::Null), status)
        })
        .collect();
    let first = likes.first().copied().flatten()?;
    let playlist_id = first.pointer("/target/playlistId").and_then(Value::as_str)?;
    if playlist_id.is_empty() {
        return None;
    }
    if likes.iter().any(|other| other.and_then(|like| like.pointer("/target/playlistId")).and_then(Value::as_str) != Some(playlist_id)) {
        return None;
    }
    let params_key = if saved { "likeParams" } else { "removeLikeParams" };
    let params = first.get(params_key).and_then(Value::as_str).filter(|params| !params.is_empty()).map(str::to_string);
    Some(SaveCommand { playlist_id: playlist_id.to_string(), params })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn save_button(toggled: bool, playlist_id: &str, like_params: Option<&str>) -> Value {
        let mut like_endpoint = json!({ "status": "LIKE", "target": { "playlistId": playlist_id } });
        if let Some(params) = like_params {
            like_endpoint["likeParams"] = json!(params);
        }
        let mut unlike_endpoint = json!({ "status": "INDIFFERENT", "target": { "playlistId": playlist_id } });
        unlike_endpoint["removeLikeParams"] = json!("remove-params");
        json!({
            "contents": { "musicResponsiveHeaderRenderer": { "buttons": [
                { "toggleButtonRenderer": {
                    "isToggled": toggled,
                    "defaultServiceEndpoint": { "likeEndpoint": like_endpoint },
                    "toggledServiceEndpoint": { "likeEndpoint": unlike_endpoint }
                } },
                { "toggleButtonRenderer": { "isToggled": false } }
            ] } }
        })
    }

    #[test]
    fn the_saved_state_is_the_buttons_one_agreement() {
        assert_eq!(saved_state_of(&save_button(true, "PLlist", None)), Some(true));
        assert_eq!(saved_state_of(&save_button(false, "PLlist", None)), Some(false));
        assert_eq!(saved_state_of(&json!({ "contents": {} })), None);
    }

    #[test]
    fn the_save_command_names_the_buttons_list_and_params() {
        let page = save_button(false, "PLthe-list", Some("save-params"));
        let save = save_command_of(&page, true).expect("a save command");
        assert_eq!(save.playlist_id, "PLthe-list");
        assert_eq!(save.params.as_deref(), Some("save-params"));
        let remove = save_command_of(&page, false).expect("a remove command");
        assert_eq!(remove.params.as_deref(), Some("remove-params"));
    }

    #[test]
    fn a_wrapped_like_is_found_but_the_unauthenticated_wrap_is_not() {
        let mut page = save_button(false, "PLlist", None);
        let wrapped = json!({ "modal": { "commands": [{ "likeEndpoint": { "status": "LIKE", "target": { "playlistId": "PLwrapped" } } }] } });
        page.pointer_mut("/contents/musicResponsiveHeaderRenderer/buttons/0/toggleButtonRenderer").unwrap()["defaultServiceEndpoint"] = wrapped;
        assert_eq!(save_command_of(&page, true).map(|command| command.playlist_id).as_deref(), Some("PLwrapped"));
        let unauthenticated = json!({ "unauthenticatedCommand": { "likeEndpoint": { "status": "LIKE", "target": { "playlistId": "PLno" } } } });
        page.pointer_mut("/contents/musicResponsiveHeaderRenderer/buttons/0/toggleButtonRenderer").unwrap()["defaultServiceEndpoint"] = unauthenticated;
        assert!(save_command_of(&page, true).is_none());
    }
}
