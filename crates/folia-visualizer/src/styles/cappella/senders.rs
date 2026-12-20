// Resolving TTML agent ids into stable chat senders, ported from `cappellaMessageSenders.ts`.

use folia_core::Line;

/// Which side of the chat a bubble sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn flipped(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// `CappellaMessageSender`: the speaker of one bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    pub side: Side,
    pub avatar_index: usize,
}

/// The original's `createCappellaAgentSenderResolver`: when a song carries two or more
/// distinct TTML agent ids, the first one takes the right side and the rest cycle the left.
/// Returns `None` when the song has fewer than two agents (sequencing takes over instead).
pub struct AgentResolver {
    right_agent: String,
    left_agents: Vec<String>,
    right_avatar_index: usize,
    left_avatar_count: usize,
}

impl AgentResolver {
    pub fn resolve(&self, line: &Line) -> Option<Sender> {
        let agent = normalized(line)?;
        if agent == self.right_agent {
            return Some(Sender { side: Side::Right, avatar_index: self.right_avatar_index });
        }
        let position = self.left_agents.iter().position(|candidate| candidate == agent)?;
        Some(Sender { side: Side::Left, avatar_index: position % self.left_avatar_count.max(1) })
    }
}

fn normalized(line: &Line) -> Option<&str> {
    line.agent_id.as_deref().map(str::trim).filter(|id| !id.is_empty())
}

/// Builds the resolver for one song's lines, or `None` when agents are absent.
pub fn agent_resolver(lines: &[Line], right_avatar_index: usize, left_avatar_count: usize) -> Option<AgentResolver> {
    let mut ids: Vec<&str> = Vec::new();
    for line in lines {
        if let Some(agent) = normalized(line) {
            if !ids.contains(&agent) {
                ids.push(agent);
            }
        }
    }
    if ids.len() < 2 {
        return None;
    }
    let right_agent = ids[0].to_string();
    let left_agents = ids[1..].iter().map(|id| id.to_string()).collect();
    Some(AgentResolver { right_agent, left_agents, right_avatar_index, left_avatar_count })
}
