use folia_mods::{build_fetch_response, fetch_response_json, fetch_response_text, net_failure, net_unavailable, prepare_fetch_init};
use serde_json::{Value,json};

#[test]
fn net_service_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/net-service-fixture.json")).unwrap();
 let init=json!({"method":"POST","responseType":"arrayBuffer","session":"s1","headers":{"h":"v"}});
 assert_eq!(prepare_fetch_init(&init,true),fixture["sourceCall"][0][2]);
 let raw=json!({"status":200,"statusText":"OK","headers":{"a":"b"},"body":"{\"x\":1}"});
 let response=build_fetch_response(&raw,true);
 assert_eq!(response.ok,fixture["sourceTextResponse"]["ok"]);
 assert_eq!(response.status,fixture["sourceTextResponse"]["status"].as_u64().unwrap());
 assert_eq!(response.headers,fixture["sourceTextResponse"]["headers"]);
 assert_eq!(fetch_response_text(&raw),fixture["sourceTextResponse"]["text"]);
 assert_eq!(fetch_response_json(&raw).unwrap(),fixture["sourceTextResponse"]["json"]);
 assert_eq!(json!(response.bytes.unwrap()),fixture["sourceTextResponse"]["bytes"]);
 let raw64=json!({"status":404,"statusText":"No","headers":{},"bodyBase64":"aOk="});
 let response=build_fetch_response(&raw64,true);
 assert_eq!(response.ok,fixture["sourceBase64"]["ok"]);
 assert_eq!(fetch_response_text(&raw64),fixture["sourceBase64"]["textBeforeBuffer"]);
 assert_eq!(json!(response.bytes.unwrap()),fixture["sourceBase64"]["bytes"]);
 assert_eq!(fetch_response_text(&raw64),fixture["sourceBase64"]["textAfterBuffer"]);
 assert_eq!(prepare_fetch_init(&json!({"responseType":"arrayBuffer"}),true),fixture["base64Call"][0][2]);
 let ordinary_init=json!({"responseType":"arrayBuffer","session":"s1","other":2});
 assert_eq!(prepare_fetch_init(&ordinary_init,false),fixture["ordinaryCall"][0][2]);
 let ordinary=build_fetch_response(&json!({"status":201,"statusText":"Made","headers":{"x":"y"},"body":"abc"}),false);
 assert_eq!(ordinary.status,fixture["ordinary"]["status"].as_u64().unwrap());
 assert_eq!(ordinary.bytes.is_none(),!fixture["ordinary"]["hasArrayBuffer"].as_bool().unwrap());
 assert_eq!(net_failure(Some("denied")),fixture["failure"]["error"]);
 assert_eq!(net_unavailable("export"),fixture["exportContext"]["error"]);
}
