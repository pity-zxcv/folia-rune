use crate::thememath::{Rgb,parse_theme_color,rgb_to_hex};
use serde_json::{Value,json};

pub const LOGIN_DONE_FRONT:f64=110.0;
pub const LOGIN_DONE_SHOWN:f64=740.0;
pub const LOGIN_DONE_LEAVE:f64=1260.0;
pub const LOGIN_DONE_END:f64=1800.0;
const RING_PERIOD_MS:f64=1800.0;

type Ease=fn(f64)->f64;
fn bezier(points:[f64;4])->impl Fn(f64)->f64{
    let [x1,y1,x2,y2]=points;
    move |x|{
        if x<=0.0{return 0.0}
        if x>=1.0{return 1.0}
        let curve=|t:f64,a:f64,b:f64|(((1.0-3.0*b+3.0*a)*t+(3.0*b-6.0*a))*t+3.0*a)*t;
        let slope=|t:f64,a:f64,b:f64|(3.0*(1.0-3.0*b+3.0*a)*t+2.0*(3.0*b-6.0*a))*t+3.0*a;
        let mut t=x;
        for _ in 0..8{
            let s=slope(t,x1,x2);
            if s.abs()<1e-4{break}
            t=(t-(curve(t,x1,x2)-x)/s).clamp(0.0,1.0);
        }
        curve(t,y1,y2)
    }
}
fn out(x:f64)->f64{bezier([0.22,1.0,0.36,1.0])(x)}
fn standard(x:f64)->f64{bezier([0.4,0.0,0.2,1.0])(x)}
fn in_out(x:f64)->f64{bezier([0.65,0.0,0.35,1.0])(x)}
fn linear(x:f64)->f64{x}
fn part(t:f64,from:f64,to:f64,ease:Ease)->f64{ease(((t-from)/(to-from)).clamp(0.0,1.0))}
fn mix(a:f64,b:f64,k:f64)->f64{a+(b-a)*k}

pub fn login_done_frame(scan:Option<f64>,confirm:Option<f64>,read:Option<f64>,clock:f64)->Value{
    let s=scan.or(confirm).unwrap_or(f64::NEG_INFINITY);
    let c=confirm.unwrap_or(f64::NEG_INFINITY);
    let g=read.unwrap_or(f64::NEG_INFINITY);
    let l=g-LOGIN_DONE_LEAVE;
    let gone=1.0-part(g,0.0,140.0,standard);
    let ring_strength=part(s,450.0,650.0,out)*(1.0-part(c,0.0,150.0,standard));
    let landed=part(g,200.0,640.0,out);
    let pinged=part(g,520.0,960.0,out);
    let words=1.0-part(l,0.0,140.0,standard);
    let flown=((l-40.0)/480.0).clamp(0.0,1.0);
    let rings=[0.0,0.5].iter().map(|offset|{
        let raw=(clock/RING_PERIOD_MS+offset)%1.0;
        let at=(raw+1.0)%1.0;
        json!({"at":out(at),"opacity":ring_strength*(1.0-at)*0.5})
    }).collect::<Vec<_>>();
    let flight=(l>=0.0).then(||json!({"across":in_out(flown),"down":standard(flown),"opacity":1.0-part(l,510.0,540.0,linear),"ring":1.0-in_out(flown),"mark":part(l,180.0,380.0,standard)})).unwrap_or(Value::Null);
    json!({
        "source":1.0-part(s,0.0,110.0,standard),
        "cover":part(s,0.0,420.0,out).max(part(g,0.0,LOGIN_DONE_FRONT,out)),
        "disc":part(s,180.0,460.0,out)*gone,
        "phone":part(s,200.0,460.0,out)*(1.0-part(c,0.0,200.0,standard)),
        "person":part(c,120.0,400.0,out)*gone,
        "rings":rings,
        "arc":{"opacity":part(c,100.0,350.0,out)*gone,"turn":(clock*0.3)%360.0},
        "gather":part(g,0.0,LOGIN_DONE_FRONT,in_out),
        "front":if g>=LOGIN_DONE_FRONT{json!(part(g,LOGIN_DONE_FRONT,570.0,in_out))}else{Value::Null},
        "light":0.16*part(g,110.0,220.0,standard)*(1.0-part(g,430.0,570.0,standard)),
        "picture":{"opacity":part(g,200.0,340.0,standard),"lift":1.0-part(g,200.0,640.0,in_out),"scale":mix(1.2,1.0,landed),"settle":landed},
        "line1":part(g,250.0,530.0,out),
        "line2":part(g,290.0,610.0,out),
        "watermark":{"opacity":part(g,220.0,620.0,standard),"drift":1.0-part(g,140.0,940.0,out)},
        "ping":{"opacity":if pinged>0.0&&pinged<1.0{(1.0-pinged)*0.5}else{0.0},"scale":mix(1.0,1.7,pinged)},
        "tick":part(g,560.0,LOGIN_DONE_SHOWN,out),
        "leaving":l>=0.0,
        "words":words,
        "flight":flight,
        "ended":g>=LOGIN_DONE_END,
    })
}

pub fn login_done_plays(reduced_motion:bool)->bool{!reduced_motion}
pub fn login_done_playing(open:bool,still:bool,scene:&str,done:bool)->bool{!still&&(done||(open&&(scene=="scanned"||scene=="reading"||scene=="checking")))}
pub fn login_done_landing(open:bool,still:bool,confirmed:bool,done:bool,provider_id:Option<&str>)->Option<String>{if !still&&(done||(open&&confirmed)){provider_id.map(str::to_owned)}else{None}}

fn linearize(channel:f64)->f64{let value=channel/255.0;if value<=0.04045{value/12.92}else{((value+0.055)/1.055).powf(2.4)}}
fn delinearize(value:f64)->f64{let clamped=value.clamp(0.0,1.0);(255.0*(if clamped<=0.0031308{12.92*clamped}else{1.055*clamped.powf(1.0/2.4)-0.055})).round()}

fn rgb_to_oklch(rgb:Rgb)->(f64,f64,f64){
    let lr=linearize(rgb.r);let lg=linearize(rgb.g);let lb=linearize(rgb.b);
    let l=(0.4122214708*lr+0.5363325363*lg+0.0514459929*lb).cbrt();
    let m=(0.2119034982*lr+0.6806995451*lg+0.1073969566*lb).cbrt();
    let s=(0.0883024619*lr+0.2817188376*lg+0.6299787005*lb).cbrt();
    let a=1.9779984951*l-2.428592205*m+0.4505937099*s;
    let bb=0.0259040371*l+0.7827717662*m-0.808675766*s;
    (0.2104542553*l+0.793617785*m-0.0040720468*s,a.hypot(bb),bb.atan2(a))
}
fn oklch_to_rgb((l,c,h):(f64,f64,f64))->Rgb{
    let a=c*h.cos();let b=c*h.sin();
    let ll=(l+0.3963377774*a+0.2158037573*b).powi(3);
    let mm=(l-0.1055613458*a-0.0638541728*b).powi(3);
    let ss=(l-0.0894841775*a-1.291485548*b).powi(3);
    Rgb{r:delinearize(4.0767416621*ll-3.3077115913*mm+0.2309699292*ss),g:delinearize(-1.2684380046*ll+2.6097574011*mm-0.3413193965*ss),b:delinearize(-0.0041960863*ll-0.7034186147*mm+1.707614701*ss)}
}

pub fn platform_shades(color:&str)->Value{
    let Some(rgb)=parse_theme_color(color)else{return json!({"light":color,"dark":color,"corner":"transparent","tick":color,"surface":color})};
    let base=rgb_to_oklch(rgb);
    let shade=|lightness:f64,chroma:f64|oklch_to_rgb((lightness.clamp(0.0,1.0),chroma,base.2));
    let light=rgb_to_hex(shade(base.0+0.04,base.1));
    let dark=rgb_to_hex(shade(base.0-0.075,base.1+0.01));
    let deep=shade(base.0-0.13,base.1+0.01);
    let corner=format!("rgba({}, {}, {}, 0.7)",deep.r as i32,deep.g as i32,deep.b as i32);
    let tick=rgb_to_hex(shade(base.0.min(0.58),base.1));
    let surface=format!("radial-gradient(85% 120% at 10% -12%, rgba(255, 255, 255, 0.1), transparent 60%), radial-gradient(75% 110% at 104% 112%, {corner}, transparent 64%), linear-gradient(135deg, {light}, {color} 46%, {dark})");
    json!({"light":light,"dark":dark,"corner":corner,"tick":tick,"surface":surface})
}
