use serde_json::{Map,Value,json};

fn provider_error(code:&str,message:String,provider_id:&str)->Value{
    json!({"name":"OnlineProviderError","message":message,"code":code,"providerId":provider_id,"httpStatus":Value::Null})
}

/// Validation and self-parameter injection of `omni.requestProviderRaw`, in upstream order.
/// `rule_access` is `None` both for an unknown endpoint and a provider without that endpoint.
pub fn validate_raw_request(
    provider_id:&str,
    endpoint:&str,
    rule_access:Option<&str>,
    self_param:Option<&str>,
    params:&Value,
    reserved:&[String],
    provider_problem:Option<&str>,
    signed_in_user_id:Option<&str>,
)->Result<Value,Value>{
    if rule_access.is_none()||rule_access==Some("denied"){
        return Err(provider_error("unsupported",format!("{endpoint} is not open to raw requests"),provider_id))
    }
    if let Some(object)=params.as_object(){
        if let Some((name,_))=object.iter().find(|(name,_)|reserved.iter().any(|reserved|reserved==*name)){
            return Err(provider_error("unsupported",format!("The parameter {name} is set by the host"),provider_id))
        }
    }
    if let Some(problem)=provider_problem{
        return Err(provider_error("unsupported",format!("Refused parameters for {endpoint}: {problem}"),provider_id))
    }
    let mut sent=params.clone();
    if let Some(self_param)=self_param{
        if sent.get(self_param).is_none(){
            let Some(user_id)=signed_in_user_id else{
                return Err(provider_error("auth-required",format!("{endpoint} is about the signed-in account, and nobody is signed in"),provider_id))
            };
            if !sent.is_object(){sent=Value::Object(Map::new())}
            sent.as_object_mut().unwrap().insert(self_param.into(),json!(user_id));
        }
    }
    Ok(sent)
}
