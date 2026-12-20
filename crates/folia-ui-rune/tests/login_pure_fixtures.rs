use folia_ui_rune::login_done::{login_done_frame,login_done_landing,login_done_playing,login_done_plays,platform_shades};
use folia_ui_rune::popover_place::place_popover;
use serde_json::Value;

fn close(got:&Value,want:&Value,path:&str){
    match(want,got){
        (Value::Number(a),Value::Number(b))=>{let a=a.as_f64().unwrap();let b=b.as_f64().unwrap();assert!((a-b).abs()<1e-10,"{path}: {b} != {a}")},
        (Value::Array(a),Value::Array(b))=>{assert_eq!(a.len(),b.len(),"{path}.len");for(i,(x,y))in a.iter().zip(b).enumerate(){close(y,x,&format!("{path}[{i}]"))}},
        (Value::Object(a),Value::Object(b))=>{assert_eq!(a.len(),b.len(),"{path}.keys");for(key,x)in a{assert!(b.contains_key(key),"{path}.{key} missing");close(&b[key],x,&format!("{path}.{key}"))}},
        _=>assert_eq!(got,want,"{path}"),
    }
}
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}

#[test]
fn popover_place_matches_upstream_fixture(){
    let f:Value=serde_json::from_str(include_str!("fixtures/login-pure-fixture.json")).unwrap();
    for(label,anchor,layer,container,side,align,fill)in[
        ("underStart",(100,100,50,20),(100,40),(0,0,400,300,0,0),"under","start",false),
        ("underEnd",(100,100,50,20),(100,40),(0,0,400,300,0,0),"under","end",false),
        ("flipToOver",(100,220,50,20),(100,80),(0,0,400,300,0,0),"under","center",false),
        ("moreRoomUnder",(100,160,50,20),(100,200),(0,0,400,300,0,0),"over","center",false),
        ("fillScroll",(100,100,50,20),(100,40),(0,0,400,300,13,17),"under","start",true),
        ("clampLeft",(1,100,50,20),(100,40),(0,0,400,300,0,0),"under","start",false),
        ("clampRight",(390,100,50,20),(100,40),(0,0,400,300,0,0),"under","start",false),
    ]{
        let anchor=serde_json::json!({"left":anchor.0,"top":anchor.1,"width":anchor.2,"height":anchor.3});
        let layer=serde_json::json!({"width":layer.0,"height":layer.1});
        let container=serde_json::json!({"left":container.0,"top":container.1,"width":container.2,"height":container.3,"scrollLeft":container.4,"scrollTop":container.5});
        close(&place_popover(&anchor,&layer,&container,side,align,fill),&row(&f,label)["out"],label);
    }
}

#[test]
fn platform_shades_match_upstream_fixture(){
    let f:Value=serde_json::from_str(include_str!("fixtures/login-pure-fixture.json")).unwrap();
    for color in ["#ff0000","#31c27c","yellow","rgb(1,2,3)","not-a-color"]{
        close(&platform_shades(color),&row(&f,&format!("shade:{color}"))["out"],color);
    }
}

#[test]
fn login_done_frames_match_upstream_fixture(){
    let f:Value=serde_json::from_str(include_str!("fixtures/login-pure-fixture.json")).unwrap();
    for(label,scan,confirm,read,clock)in[
        ("frame:initial",None,None,None,0.0),
        ("frame:scanning",Some(0.0),None,None,500.0),
        ("frame:confirming",Some(0.0),Some(100.0),None,500.0),
        ("frame:landed",Some(0.0),Some(100.0),Some(700.0),1000.0),
        ("frame:leaving",Some(0.0),Some(100.0),Some(1400.0),2000.0),
        ("frame:browserDone",None,Some(20.0),Some(200.0),1000.0),
    ]{close(&login_done_frame(scan,confirm,read,clock),&row(&f,label)["out"],label)}
    assert!(!login_done_plays(true));assert!(login_done_plays(false));
}

#[test]
fn login_done_controls_match_upstream_fixture(){
    let f:Value=serde_json::from_str(include_str!("fixtures/login-control-fixture.json")).unwrap();
    for row in f["rows"].as_array().unwrap(){
        if row["label"]=="playing"{
            let got=login_done_playing(row["open"].as_bool().unwrap(),row["still"].as_bool().unwrap(),row["scene"].as_str().unwrap(),row["done"].as_bool().unwrap());
            assert_eq!(got,row["out"].as_bool().unwrap(),"playing {row}");
        }else{
            let provider=row["providerId"].as_str();
            let got=login_done_landing(row["open"].as_bool().unwrap(),row["still"].as_bool().unwrap(),row["confirmed"].as_bool().unwrap(),row["done"].as_bool().unwrap(),provider);
            assert_eq!(got.as_deref(),row["out"].as_str(),"landing {row}");
        }
    }
}
