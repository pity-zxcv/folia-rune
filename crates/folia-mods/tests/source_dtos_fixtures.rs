use folia_mods::{
    is_folium_source_song, to_host_collection, to_host_page, to_host_song, to_host_user, to_source_collection,
    to_source_collection_or_id, to_source_song, to_source_song_or_id, to_source_user,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/source-dtos-fixture.json")).expect("fixture")
}

fn source_song() -> Value {
    json!({
        "id":"media1","publicId":"public1","title":"Song",
        "artists":[{"id":"ar1","name":"Artist"},{"id":"ar2","name":"No Ref","ref":false},{"id":"","name":""},"bad"],
        "album":{"id":"al1","name":"Album","coverUrl":"cover-album"},
        "durationMs":123000,"aliases":["a","",1,"b"],"translatedTitles":["tr"],
        "pureMusic":true,"video":true,"kind":"episode","replayGain":{"track":-1},
        "lyricIds":{"qq":"qqid","kugou":"kgid","other":"x","bad":1},
        "row":{"id":"row1","listenCount":9},"data":{"custom":1}
    })
}

fn host_song() -> Value {
    json!({
        "id":"public1","name":"Song",
        "artists":[{"id":"ar1","name":"Artist","catalogRef":{"providerId":"netease","kind":"artist","id":"ar1"}},{"id":"ar2","name":"No Ref"}],
        "album":{"id":"al1","name":"Album","coverUrl":"cover-album","catalogRef":{"providerId":"netease","kind":"album","id":"al1"}},
        "durationMs":123000,"aliases":["a","b"],"translatedNames":["tr"],"isPureMusic":true,"isVideo":true,"itemKind":"episode",
        "qqMid":"qqlegacy","kgHash":"kglegacy","collectionRowId":"row1","listenCount":9,
        "replayGain":{"track":-1},"fee":1,"privilege":null,"sourceType":"legacy",
        "sourceRef":{"kind":"online","providerId":"netease","mediaId":"media1","variant":"v","providerData":{
            "custom":1,"@lyricIds":{"qq":"qqid","kugou":"kgid","bad":1},"extra":"x"
        }}
    })
}

fn source_collection() -> Value {
    json!({
        "id":123,"name":"Collection","type":"","coverUrl":" cover ","description":"desc",
        "trackCount":10,"albumCount":2,"publishedAt":100,"playCount":200,"updatedAt":300,"tracksUpdatedAt":400,
        "isOwned":true,"creator":{"id":7,"nickname":"User","avatarUrl":"av","backgroundUrl":"bg","vipType":2},
        "artists":[{"id":"ar1","name":"Artist"}],"aliases":["al"],"publisher":"pub","isLiked":true,"listeningRank":"week",
        "personalFm":{"mode":"DEFAULT","scene":"drive","station":"st"},"data":{"c":1}
    })
}

fn host_collection() -> Value {
    json!({
        "providerId":"netease","id":"123","name":"Collection","type":"playlist","coverUrl":"cover","description":"desc",
        "trackCount":10,"albumCount":2,"isOwned":true,
        "creator":{"id":"7","nickname":"User","avatarUrl":"av","backgroundUrl":"bg","vipType":2},
        "artists":[{"id":"ar1","name":"Artist"}],"aliases":["al"],"publishedAt":100,"publisher":"pub","playCount":200,
        "updatedAt":300,"tracksUpdatedAt":400,"isLiked":true,"listeningRank":"week",
        "personalFm":{"mode":"DEFAULT","scene":"drive","station":"st"},"providerData":{"c":1}
    })
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

#[test]
fn source_dtos_match_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(
        vec![
            is_folium_source_song(&Value::Null),
            is_folium_source_song(&json!([])),
            is_folium_source_song(&json!({})),
            is_folium_source_song(&json!({"id":"","title":"x"})),
            is_folium_source_song(&json!({"id":"x"})),
            is_folium_source_song(&json!({"id":"x","title":""})),
            is_folium_source_song(&json!({"id":"x","title":"x"})),
        ],
        fixture[0][1].as_array().unwrap().iter().filter_map(Value::as_bool).collect::<Vec<_>>()
    );
    assert_eq!(normalize_numbers(&to_host_song("netease", &source_song())), fixture[1][1]);
    assert_eq!(normalize_numbers(&to_host_song("netease", &json!({"id":"m","title":"T"}))), fixture[2][1]);
    assert_eq!(normalize_numbers(&to_source_song(&host_song())), fixture[3][1]);
    assert_eq!(
        json!([to_source_song_or_id(&json!("x")), to_source_song_or_id(&json!(12)), json!("object")]),
        fixture[4][1]
    );
    let users = vec![
        to_host_user(&Value::Null),
        to_host_user(&json!({"id":7,"nickname":"User","avatarUrl":"","backgroundUrl":"bg","vipType":2})),
        to_source_user(&json!({"id":7,"nickname":"User","avatarUrl":"av","vipType":2})),
    ];
    assert_eq!(normalize_numbers(&json!(users)), fixture[5][1]);
    assert_eq!(normalize_numbers(&to_host_collection("netease", &source_collection())), fixture[6][1]);
    assert_eq!(normalize_numbers(&to_source_collection(&host_collection())), fixture[7][1]);
    assert_eq!(
        json!([to_source_collection_or_id(&json!("c")), to_source_collection_or_id(&json!(3)), json!("object")]),
        fixture[8][1]
    );

    let pages = vec![
        to_host_page(&Value::Null, 5.0, |item| Some(item.clone())),
        to_host_page(&json!({"items":[{"bad":true},{"id":"x","title":"T"}],"total":9,"hasMore":true}), 5.0, |item| {
            is_folium_source_song(item).then(|| item.clone())
        }),
        to_host_page(&json!({"items":[1,2],"nextOffset":99}), 5.0, |item| Some(item.clone())),
    ];
    assert_eq!(normalize_numbers(&json!(pages)), fixture[9][1]);
}
