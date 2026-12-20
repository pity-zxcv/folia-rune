pub const PONDER_HOLD_DURATION_MS:u64=400;

pub struct PonderHoldModel{
    duration_ms:f64,
    due_at:Option<f64>,
    full_count:usize,
}
impl PonderHoldModel{
    pub fn new(duration_ms:f64)->Self{Self{duration_ms,due_at:None,full_count:0}}
    pub fn press(&mut self,now_ms:f64)->bool{
        if self.due_at.is_some(){return false}
        self.due_at=Some(now_ms+self.duration_ms);true
    }
    pub fn release(&mut self)->bool{
        if self.due_at.is_none(){return false}
        self.due_at=None;true
    }
    pub fn advance(&mut self,now_ms:f64){
        if self.due_at.is_some_and(|due|now_ms>=due){self.due_at=None;self.full_count+=1}
    }
    pub fn full_count(&self)->usize{self.full_count}
    pub fn pending(&self)->usize{usize::from(self.due_at.is_some())}
}
