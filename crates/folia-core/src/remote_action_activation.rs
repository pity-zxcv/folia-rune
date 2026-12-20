// Construct the activation payload a remote action carries back to the host.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteActionsSnapshotKey {
    pub epoch: u64,
    pub track_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteActionDescriptorKey {
    pub handle: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteActionActivation {
    #[serde(rename = "type")]
    pub kind: String,
    pub epoch: u64,
    pub handle: String,
    pub track_key: Option<String>,
}

pub fn create_remote_action_activation(
    snapshot: &RemoteActionsSnapshotKey,
    item: &RemoteActionDescriptorKey,
) -> RemoteActionActivation {
    RemoteActionActivation {
        kind: "remote-action".to_owned(),
        epoch: snapshot.epoch,
        handle: item.handle.clone(),
        track_key: snapshot.track_key.clone(),
    }
}
