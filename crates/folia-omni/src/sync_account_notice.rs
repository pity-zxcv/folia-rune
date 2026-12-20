use serde_json::{Value,json};

/// The one status message `syncAccountData` shows for an account sync result. Other outcomes are silent.
pub fn sync_account_status_message(status:&str)->Value{
    match status{
        "synced"=>json!({"type":"success","text":"status.dataSynced"}),
        "ran-out"=>json!({"type":"error","text":"status.loginExpired"}),
        "failed"=>json!({"type":"error","text":"status.syncFailed"}),
        _=>Value::Null,
    }
}
