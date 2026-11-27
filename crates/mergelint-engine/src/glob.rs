pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    runs_through(
        &pattern,
        &path,
        |part| *part == "**",
        |part, name| name_matches(part, name),
    )
}

fn name_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    runs_through(
        &pattern,
        &name,
        |sign| *sign == '*',
        |sign, letter| *sign == '?' || sign == letter,
    )
}

fn runs_through<P, T>(
    pattern: &[P],
    text: &[T],
    takes_any_run: impl Fn(&P) -> bool,
    takes: impl Fn(&P, &T) -> bool,
) -> bool {
    let (mut at, mut read) = (0, 0);
    let mut last_run: Option<(usize, usize)> = None;
    while read < text.len() {
        match (pattern.get(at), last_run) {
            (Some(part), _) if takes_any_run(part) => {
                last_run = Some((at, read));
                at += 1;
            }
            (Some(part), _) if takes(part, &text[read]) => {
                at += 1;
                read += 1;
            }
            (_, Some((run, taken))) => {
                last_run = Some((run, taken + 1));
                at = run + 1;
                read = taken + 1;
            }
            (_, None) => return false,
        }
    }
    pattern[at..].iter().all(takes_any_run)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_pattern_is_matched_against_the_whole_path_from_the_root() {
        let cases = [
            ("db/migrations/**", "db/migrations/001_users.sql", true),
            ("db/migrations/**", "db/migrations/2026/001.sql", true),
            ("db/migrations/**", "db/migrations", true),
            ("db/migrations/**", "app/db/migrations/001.sql", false),
            ("**/migrations/**", "app/db/migrations/001.sql", true),
            ("**/*.sql", "001.sql", true),
            ("**/*.sql", "db/a/001.sql", true),
            ("*.sql", "db/001.sql", false),
            ("*.sql", "001.sql", true),
            ("src/*.rs", "src/lib.rs", true),
            ("src/*.rs", "src/a/lib.rs", false),
            ("src/lib.?s", "src/lib.rs", true),
            ("src/lib.?s", "src/lib.s", false),
            ("Cargo.toml", "Cargo.toml", true),
            ("Cargo.toml", "cargo.toml", false),
            ("a*b*c", "aXbYc", true),
            ("a*b*c", "aXbY", false),
            ("**", "anything/at/all", true),
            ("**/a/**/b", "x/a/y/a/z/b", true),
            ("**/a/**/b", "x/a/y/a/z/c", false),
            ("a/**", "a", true),
            ("a/**/b", "a/b", true),
            ("docs/?.md", "docs/日.md", true),
            ("docs/??.md", "docs/日.md", false),
            ("docs/*本.md", "docs/日本.md", true),
            ("*a*a*a*a*a*a*a*a*a*a*a*a*b", &"a".repeat(64), false),
            (
                "**/x/**/x/**/x/**/x/**/x/**/x/**/x/**/x/**/y",
                &"x/".repeat(48),
                false,
            ),
        ];
        for (pattern, path, expected) in cases {
            assert_eq!(matches(pattern, path), expected, "{pattern} on {path}");
        }
    }
}
