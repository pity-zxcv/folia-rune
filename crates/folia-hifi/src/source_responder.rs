use ring::rand::{SecureRandom,SystemRandom};
use serde_json::{Value,json};
use std::collections::HashMap;

#[derive(Default)]
pub struct HifiSourceResponderModel{sources:HashMap<String,Vec<u8>>}

impl HifiSourceResponderModel{
    pub fn register(&mut self,source_key:&str,bytes:Vec<u8>){self.sources.insert(source_key.to_owned(),bytes);}
    pub fn unregister(&mut self,source_key:&str){self.sources.remove(source_key);}
    pub fn clear(&mut self){self.sources.clear();}
    pub fn has(&self,source_key:&str)->bool{self.sources.contains_key(source_key)}

    /// Blob slicing semantics: an overlong tail read clips at EOF; invalid integer ranges fail.
    pub fn read(&self,source_key:&str,offset:f64,length:f64)->Value{
        let Some(file)=self.sources.get(source_key)else{return json!({"status":"unknown-source"})};
        let valid=offset.is_finite()&&length.is_finite()&&offset>=0.0&&length>=0.0&&offset.fract()==0.0&&length.fract()==0.0&&offset<=i64::MAX as f64&&length<=i64::MAX as f64;
        if !valid{return json!({"status":"failed"})}
        let start=offset as usize;
        let end=start.saturating_add(length as usize).min(file.len());
        let data=if start>=file.len(){Vec::new()}else{file[start..end].to_vec()};
        json!({"status":"ok","data":data})
    }
}

/// 32 lowercase hexadecimal characters, matching the main-process sourceKey validation shape.
pub fn create_hifi_source_key()->String{
    let mut bytes=[0u8;16];let _=SystemRandom::new().fill(&mut bytes);
    bytes.iter().map(|byte|format!("{byte:02x}")).collect()
}
