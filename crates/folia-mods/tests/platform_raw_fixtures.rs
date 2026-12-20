use folia_mods::{RawAccess,check_platform_raw_access,check_platform_raw_params,describe_platform_raw,platform_failure_code};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn reserved()->Vec<String>{vec!["cookie".into(),"proxy".into(),"realIP".into()]}
fn read()->Vec<String>{vec!["platform.demo.read".into()]}
fn message(error:Value)->String{error["message"].as_str().unwrap().to_owned()}
fn code(error:Value)->String{error["code"].as_str().unwrap().to_owned()}
#[test]
fn platform_raw_validation_permission_and_failure_codes_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/platformraw-fixture.json")).unwrap();
 assert_eq!(describe_platform_raw(true,Some("demo-music-api"),Some("1.0.0")),row(&f,"describe")["out"]);
 assert_eq!(describe_platform_raw(false,None,None),row(&f,"describeUnsupported")["out"]);
 assert_eq!(code(check_platform_raw_access(false,Some(RawAccess::Read),"demo",&read()).unwrap_err()),row(&f,"unsupportedPlatform")["out"].as_str().unwrap());
 assert_eq!(code(check_platform_raw_access(true,None,"demo",&read()).unwrap_err()),row(&f,"unknownEndpoint")["out"].as_str().unwrap());
 assert_eq!(code(check_platform_raw_access(true,Some(RawAccess::Denied),"demo",&read()).unwrap_err()),row(&f,"deniedEndpoint")["out"].as_str().unwrap());
 assert_eq!(code(check_platform_raw_access(true,Some(RawAccess::Read),"demo",&[]).unwrap_err()),row(&f,"readWithoutPermission")["out"].as_str().unwrap());
 assert_eq!(code(check_platform_raw_access(true,Some(RawAccess::Write),"demo",&read()).unwrap_err()),row(&f,"writeWithoutPermission")["out"].as_str().unwrap());
 assert!(check_platform_raw_access(true,Some(RawAccess::Read),"demo",&read()).is_ok());
 for(label,params)in[
  ("arrayParams",json!([1])),("badName",json!({"cookie[a]":"x"})),("reserved",json!({"proxy":"http://evil.example"})),("big",json!({"big":"x".repeat(20_000)})),
 ]{
  assert_eq!(message(check_platform_raw_params(Some(&params),&reserved()).unwrap_err()),row(&f,&format!("invalid:{label}"))["out"].as_str().unwrap(),"{label}");
 }
 assert!(check_platform_raw_params(None,&reserved()).is_ok());assert!(check_platform_raw_params(Some(&json!({"id":"32311"})),&reserved()).is_ok());
 for(label,signed,provider_code,http_status,retry)in[
  ("authAnonymous",false,Some("auth-required"),None,false),("authSignedIn",true,Some("auth-required"),None,false),("http429",true,Some("unavailable"),Some(429),false),("vip",true,Some("subscription-required"),None,false),("unsupported",true,Some("unsupported"),None,false),("ordinary",true,None,None,false),
 ]{
  assert_eq!(platform_failure_code(provider_code,http_status,retry,signed),row(&f,&format!("failure:{label}"))["out"].as_str().unwrap(),"{label}");
 }
}
