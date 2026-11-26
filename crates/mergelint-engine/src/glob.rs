pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    folders(&pattern, &path)
}

fn folders(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skipped| folders(rest, &path[skipped..])),
        Some((first, rest)) => path.split_first().is_some_and(|(name, remaining)| {
            name_matches(first.as_bytes(), name.as_bytes()) && folders(rest, remaining)
        }),
    }
}

fn name_matches(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|skipped| name_matches(rest, &name[skipped..])),
        Some((b'?', rest)) => name
            .split_first()
            .is_some_and(|(_, remaining)| name_matches(rest, remaining)),
        Some((byte, rest)) => name
            .split_first()
            .is_some_and(|(first, remaining)| first == byte && name_matches(rest, remaining)),
    }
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
        ];
        for (pattern, path, expected) in cases {
            assert_eq!(matches(pattern, path), expected, "{pattern} on {path}");
        }
    }
}
