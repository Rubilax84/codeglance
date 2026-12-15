//! Sessions added up, all of them and by agent: what both the text and
//! the JSON report print below the sessions.

use super::{Agent, Arms, Counts, Session};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Totals {
    pub sessions: usize,
    /// `None` when no session's agent keeps subagents apart; none of no
    /// session.
    pub subagents: Option<usize>,
    pub counts: Counts,
    pub arms: Arms,
}

impl Totals {
    pub fn of<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Totals {
        let mut totals = Totals::default();
        for session in sessions {
            totals.sessions += 1;
            if let Some(subagents) = session.subagents {
                *totals.subagents.get_or_insert(0) += subagents;
            }
            totals.counts.merge(&session.counts);
            totals.arms.merge(&session.arms);
        }
        if totals.sessions == 0 {
            totals.subagents = Some(0);
        }
        totals
    }

    /// The totals of each agent with a session in `sessions`.
    pub fn by_agent(sessions: &[Session]) -> BTreeMap<Agent, Totals> {
        let mut agents: Vec<Agent> = sessions.iter().map(|session| session.agent).collect();
        agents.sort();
        agents.dedup();
        agents
            .into_iter()
            .map(|agent| {
                let own = sessions.iter().filter(|session| session.agent == agent);
                (agent, Totals::of(own))
            })
            .collect()
    }
}
