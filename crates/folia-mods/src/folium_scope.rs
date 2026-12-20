pub const MIN_INTERVAL_MS:f64=16.0;
pub const MAX_INTERVAL_MS:f64=2_147_483_647.0;

pub fn folium_every_interval(ms:f64)->f64{ms.max(MIN_INTERVAL_MS).min(MAX_INTERVAL_MS)}

pub fn validate_folium_every_ms(where_name:&str,ms:Option<f64>)->Result<(),String>{
    match ms{Some(ms)if ms.is_finite()=>Ok(()),_=>Err(format!("{where_name} every: ms must be a number"))}
}

/// Owner lifetime of `createFoliumScope`; timers, frame/size channels and callback gating are host capabilities.
pub struct FoliumScope{
    where_name:String,
    disposers:Vec<Box<dyn FnMut()>>,
    ended:bool,
}

impl FoliumScope{
    pub fn new(where_name:&str)->Self{Self{where_name:where_name.into(),disposers:vec![],ended:false}}
    pub fn ended(&self)->bool{self.ended}
    pub fn on_dispose(&mut self,mut disposer:Box<dyn FnMut()>)->Result<(),String>{
        if self.ended{disposer()}else{self.disposers.push(disposer)}
        Ok(())
    }
    pub fn validate_disposer(&self,is_function:bool)->Result<(),String>{
        if is_function{Ok(())}else{Err(format!("{} onDispose: disposer must be a function",self.where_name))}
    }
    /// Disposers run newest first before the helper channels would be released; a second end is a no-op.
    pub fn end(&mut self){
        if self.ended{return}
        self.ended=true;
        while let Some(mut disposer)=self.disposers.pop(){disposer()}
    }
}

/// Ordering of `createFoliumMountScope.adopt`: a disposer returned by mount is adopted after the helpers' own,
/// and the scope's newest-first end therefore runs it first.
pub fn adopt_mount_disposer(scope:&mut FoliumScope,disposer:Box<dyn FnMut()>){let _=scope.on_dispose(disposer);}
