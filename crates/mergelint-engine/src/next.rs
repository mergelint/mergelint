use crate::Report;
use mergelint_model::{Finding, Role, Severity};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Do {
        who: Role,
        action: String,
        because: String,
    },
    Wait {
        because: String,
    },
    Done,
}

pub fn next(report: &Report) -> Next {
    let owed = |role: Role| {
        report
            .findings
            .iter()
            .find(|finding| finding.severity == Severity::Error && finding.owed_by == role)
    };
    let act = |finding: &Finding| Next::Do {
        who: finding.owed_by,
        action: finding.action.clone(),
        because: finding.message.clone(),
    };
    match (owed(Role::Author), owed(Role::Nobody), owed(Role::Verifier)) {
        (Some(finding), _, _) => act(finding),
        (None, Some(finding), _) => Next::Wait {
            because: finding.message.clone(),
        },
        (None, None, Some(finding)) => act(finding),
        (None, None, None) => Next::Done,
    }
}
