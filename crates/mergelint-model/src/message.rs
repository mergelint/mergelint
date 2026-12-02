#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub body: String,
}

impl Message {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.replace("\r\n", "\n");
        let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
        let title = title.trim();
        if title.is_empty() {
            return Err("its first line, the title, is empty".to_owned());
        }
        Ok(Self {
            title: title.to_owned(),
            body: body.trim_start_matches('\n').trim_end().to_owned(),
        })
    }
}
