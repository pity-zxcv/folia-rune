use serde_json::{Value,json};

/// Generation guard behind every active-provider request in `omni.ts`.
#[derive(Default)]
pub struct ActiveProviderGuard{generation:u64}

impl ActiveProviderGuard{
    pub fn generation(&self)->u64{self.generation}
    pub fn invalidate(&mut self){self.generation=self.generation.wrapping_add(1)}
    pub fn begin(&self)->u64{self.generation}
    /// `withActiveProvider`'s late-response refusal: same generation and same provider id.
    pub fn settled_error(&self,began:u64,began_provider:&str,current_provider:&str)->Option<Value>{
        if began==self.generation&&began_provider==current_provider{None}else{Some(json!({"name":"AbortError","message":"Active online provider changed"}))}
    }
}
