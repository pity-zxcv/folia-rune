use folia_core::{RemoteActionDescriptorKey, RemoteActionsSnapshotKey, create_remote_action_activation};
use serde_json::Value;

#[test]
fn remote_action_activation_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/remote-activation-fixture.json")).unwrap();
    let actual = vec![
        create_remote_action_activation(
            &RemoteActionsSnapshotKey { epoch: 7, track_key: Some("track-a".into()) },
            &RemoteActionDescriptorKey { handle: "h1".into() },
        ),
        create_remote_action_activation(
            &RemoteActionsSnapshotKey { epoch: 0, track_key: None },
            &RemoteActionDescriptorKey { handle: String::new() },
        ),
    ];
    assert_eq!(serde_json::to_value(actual).unwrap(), fixture);
}
