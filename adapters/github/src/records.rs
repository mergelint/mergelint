use super::*;

impl Github {
    fn comments_of(&self, reference: &str) -> Result<(String, String), SourceError> {
        Ok(match self.place(reference)? {
            Place::Pull(at, number) => (
                format!("repos/{}/{}/issues/{number}/comments", at.owner, at.name),
                format!("repos/{}/{}/issues/comments", at.owner, at.name),
            ),
            Place::Commit(at, sha) => (
                format!("repos/{}/{}/commits/{sha}/comments", at.owner, at.name),
                format!("repos/{}/{}/comments", at.owner, at.name),
            ),
        })
    }
}

impl RecordWriter for Github {
    fn write(&self, reference: &str, comment: &str) -> Result<Option<String>, SourceError> {
        let (all, _) = self.comments_of(reference)?;
        let written = self.transport.post(&all, &json!({ "body": comment }))?;
        Ok(written["id"].as_u64().map(|id| id.to_string()))
    }

    fn amend(&self, reference: &str, written: &str, comment: &str) -> Result<(), SourceError> {
        let (_, one) = self.comments_of(reference)?;
        self.transport
            .patch(&format!("{one}/{written}"), &json!({ "body": comment }))
            .map(|_| ())
    }

    fn retire(&self, comments: &[String]) -> Result<(), SourceError> {
        let mut first = Ok(());
        for comment in comments {
            if let Err(error) = self.query(MINIMIZE, json!({ "id": comment })) {
                first = first.and(Err(error));
            }
        }
        first
    }
}
