use crate::line_rules::{LineRule,RuleShape,compile_rule};
use std::collections::HashMap;

pub const WRITTEN_RULE_LIMIT_MS:u64=100;

/// The expression of a written rule to check, or none when it removes nothing.
pub fn written_rule_expression(rule:&LineRule)->Option<String>{
    if rule.shape==RuleShape::Written&&compile_rule(rule).is_some(){Some(rule.text.trim().to_owned())}else{None}
}
pub fn written_rule_state(rule:&LineRule,verdicts:&HashMap<String,String>)->String{
    match written_rule_expression(rule){None=>"ok".into(),Some(expression)=>verdicts.get(&expression).cloned().unwrap_or_else(||"checking".into())}
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum WrittenRuleVerdict{Ok,Slow}

impl WrittenRuleVerdict{
    pub fn as_str(self)->&'static str{match self{Self::Ok=>"ok",Self::Slow=>"slow"}}
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum WrittenRuleCheckReaction{
    Ignored,
    StartTimeout{after_ms:u64},
    Settle{verdict:WrittenRuleVerdict,terminate_worker:bool},
}

/// Portable protocol state of upstream `checkWrittenRule`. The host still owns worker posting,
/// timeout scheduling and termination; this type owns exactly when those effects occur.
pub struct WrittenRuleCheckProtocol{
    running:bool,
    timeout_armed:bool,
    settled:Option<WrittenRuleVerdict>,
}

impl Default for WrittenRuleCheckProtocol{
    fn default()->Self{Self::new()}
}

impl WrittenRuleCheckProtocol{
    /// A check starts running before the empty readiness request is posted.
    pub fn new()->Self{Self{running:true,timeout_armed:false,settled:None}}

    /// Handles a worker scan snapshot. Incomplete snapshots are ignored; the first complete
    /// zero-song snapshot is the readiness signal and starts the 100 ms budget, while a complete
    /// non-empty scan settles successfully. This mirrors upstream's total-based distinction.
    pub fn on_scan(&mut self,complete:bool,total:usize)->WrittenRuleCheckReaction{
        if !self.running||!complete{return WrittenRuleCheckReaction::Ignored}
        if total==0{
            self.timeout_armed=true;
            return WrittenRuleCheckReaction::StartTimeout{after_ms:WRITTEN_RULE_LIMIT_MS}
        }
        self.finish(WrittenRuleVerdict::Ok)
    }

    /// Worker failure settles slow exactly like upstream `onerror`.
    pub fn on_error(&mut self)->WrittenRuleCheckReaction{
        if !self.running{return WrittenRuleCheckReaction::Ignored}
        self.finish(WrittenRuleVerdict::Slow)
    }

    /// Timeout expiry settles slow and asks the host to terminate the worker.
    pub fn on_timeout(&mut self)->WrittenRuleCheckReaction{
        if !self.running||!self.timeout_armed{return WrittenRuleCheckReaction::Ignored}
        self.finish(WrittenRuleVerdict::Slow)
    }

    /// Upstream cancellation stops the worker but deliberately does not settle the check.
    /// Returns whether termination must be invoked.
    pub fn cancel(&mut self)->bool{
        if !self.running{return false}
        self.running=false;
        self.timeout_armed=false;
        true
    }

    pub fn settled(&self)->Option<WrittenRuleVerdict>{self.settled}
    pub fn timeout_armed(&self)->bool{self.timeout_armed}
    pub fn running(&self)->bool{self.running}

    fn finish(&mut self,verdict:WrittenRuleVerdict)->WrittenRuleCheckReaction{
        self.running=false;
        self.timeout_armed=false;
        self.settled=Some(verdict);
        WrittenRuleCheckReaction::Settle{verdict,terminate_worker:verdict==WrittenRuleVerdict::Slow}
    }
}
