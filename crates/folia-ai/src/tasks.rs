//! `shared/ai/aiTasks.mjs`: the three AI asks and their output-token budgets — room for the
//! answer, plus room for reasoning whenever an attempt does not expect reasoning to be off.

/// Reasoning room on top of the answer when thinking cannot be switched off, or only turned down.
/// Segmentation 8192 + 24576 = 32768, the same as the old ladder's x4 last rung; theme 8192 + 16384
/// is about OpenAI's suggested 25k starting point for reasoning models; test 512 + 3584 = 4096.
pub const REASONING_ALLOWANCE_SEGMENTATION: u64 = 24576;
pub const REASONING_ALLOWANCE_THEME: u64 = 16384;
pub const REASONING_ALLOWANCE_TEST: u64 = 3584;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiTask {
    Segmentation,
    Theme,
    Test,
}

impl AiTask {
    pub fn allowance(self) -> u64 {
        match self {
            Self::Segmentation => REASONING_ALLOWANCE_SEGMENTATION,
            Self::Theme => REASONING_ALLOWANCE_THEME,
            Self::Test => REASONING_ALLOWANCE_TEST,
        }
    }
}

/// Output-token cap for one attempt, or None for "send no cap". `reasoning_off` says whether the
/// model is expected to think; falsy `answer_tokens` sends no cap, as upstream.
pub fn budget_for(task: AiTask, answer_tokens: Option<u64>, reasoning_off: bool) -> Option<u64> {
    let answer = answer_tokens.filter(|tokens| *tokens > 0)?;
    Some(answer + if reasoning_off { 0 } else { task.allowance() })
}
