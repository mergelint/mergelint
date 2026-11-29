use crate::Report;
use mergelint_model::{Actor, Finding, Role, Severity};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Do {
        who: Role,
        action: String,
        because: String,
        held_by: Option<Actor>,
    },
    Wait {
        because: String,
    },
    Done,
}

pub fn next(report: &Report) -> Next {
    let blocking = || {
        report
            .findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
    };
    let owed = |role: Role| blocking().find(|finding| finding.owed_by == role && !finding.last);
    let act = |finding: &Finding| Next::Do {
        who: finding.owed_by,
        action: finding.action.clone(),
        because: finding.message.clone(),
        held_by: finding.held_by.clone(),
    };
    if let Some(last) = blocking().find(|finding| finding.last) {
        return match (owed(Role::Author), owed(Role::Verifier)) {
            (Some(finding), _) | (None, Some(finding)) => act(finding),
            (None, None) => act(last),
        };
    }
    match (owed(Role::Author), owed(Role::Nobody), owed(Role::Verifier)) {
        (Some(finding), _, _) => act(finding),
        (None, Some(finding), _) => Next::Wait {
            because: finding.message.clone(),
        },
        (None, None, Some(finding)) => act(finding),
        (None, None, None) => Next::Done,
    }
}
