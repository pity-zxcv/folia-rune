use serde_json::{Value,json};

pub const POPOVER_GAP:f64=6.0;
pub const POPOVER_GUTTER:f64=8.0;

pub fn place_popover(anchor:&Value,layer:&Value,container:&Value,side:&str,align:&str,fill:bool)->Value{
    let scroll_left=container["scrollLeft"].as_f64().unwrap_or(0.0);
    let scroll_top=container["scrollTop"].as_f64().unwrap_or(0.0);
    let room_under=container["top"].as_f64().unwrap_or(0.0)+container["height"].as_f64().unwrap_or(0.0)-POPOVER_GUTTER-(anchor["top"].as_f64().unwrap_or(0.0)+anchor["height"].as_f64().unwrap_or(0.0)+POPOVER_GAP);
    let room_over=anchor["top"].as_f64().unwrap_or(0.0)-POPOVER_GAP-(container["top"].as_f64().unwrap_or(0.0)+POPOVER_GUTTER);
    let room=|which:&str|if which=="under"{room_under}else{room_over};
    let other=if side=="under"{"over"}else{"under"};
    let layer_h=layer["height"].as_f64().unwrap_or(0.0);
    let layer_w=layer["width"].as_f64().unwrap_or(0.0);
    let placed=if layer_h<=room(side)||(layer_h>room(other)&&room(side)>=room(other)){side}else{other};
    let width=container["width"].as_f64().unwrap_or(0.0);
    let inside=|distance:f64|POPOVER_GUTTER.max(distance.min(width-layer_w-POPOVER_GUTTER));
    let anchor_left=anchor["left"].as_f64().unwrap_or(0.0);
    let anchor_width=anchor["width"].as_f64().unwrap_or(0.0);
    let container_left=container["left"].as_f64().unwrap_or(0.0);
    let mut out=serde_json::Map::new();
    out.insert("side".into(),json!(placed));
    if fill{
        out.insert("left".into(),json!(POPOVER_GUTTER+scroll_left));
        out.insert("right".into(),json!(POPOVER_GUTTER-scroll_left));
    }else if align=="end"{
        out.insert("right".into(),json!(inside(container_left+width-(anchor_left+anchor_width))-scroll_left));
    }else{
        out.insert("left".into(),json!(inside(anchor_left-container_left+if align=="center"{(anchor_width-layer_w)/2.0}else{0.0})+scroll_left));
    }
    let anchor_top=anchor["top"].as_f64().unwrap_or(0.0);
    let anchor_height=anchor["height"].as_f64().unwrap_or(0.0);
    let container_top=container["top"].as_f64().unwrap_or(0.0);
    let container_height=container["height"].as_f64().unwrap_or(0.0);
    if placed=="under"{
        out.insert("top".into(),json!(anchor_top+anchor_height+POPOVER_GAP-container_top+scroll_top));
    }else{
        out.insert("bottom".into(),json!(container_top+container_height-anchor_top+POPOVER_GAP-scroll_top));
    }
    out.insert("maxHeight".into(),json!(room(placed).max(0.0)));
    Value::Object(out)
}
