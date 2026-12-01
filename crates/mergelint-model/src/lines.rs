#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLines {
    pub path: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub left_out: bool,
}

impl FileLines {
    pub fn left_out(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            added: Vec::new(),
            removed: Vec::new(),
            left_out: true,
        }
    }

    pub fn from_hunks(path: &str, hunks: &str) -> Self {
        let mut lines = Self {
            left_out: false,
            ..Self::left_out(path)
        };
        for line in hunks.lines() {
            if let Some(added) = line.strip_prefix('+') {
                lines.added.push(added.to_owned());
            } else if let Some(removed) = line.strip_prefix('-') {
                lines.removed.push(removed.to_owned());
            }
        }
        lines
    }

    pub fn extension(&self) -> &str {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        name.rsplit_once('.').map_or("", |(_, extension)| extension)
    }
}
