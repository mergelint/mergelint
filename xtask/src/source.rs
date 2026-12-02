const OUTSIDE: [&str; 8] = [
    "std::fs",
    "std::process",
    "std::net",
    "std::env",
    "std::thread",
    "std::time",
    "std::io",
    "std::{",
];

const LEVELS: [&str; 4] = ["#[allow(", "#![allow(", "#[expect(", "#![expect("];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub code: String,
    pub comments: Vec<(usize, String)>,
}

pub fn scan(source: &str) -> Scan {
    let chars: Vec<char> = source.chars().collect();
    let at = |index: usize| chars.get(index).copied();
    let mut code = String::new();
    let mut comments = Vec::new();
    let mut line = 1;
    let mut index = 0;
    while let Some(current) = at(index) {
        if current == '/' && at(index + 1) == Some('/') {
            let start = index;
            while at(index).is_some_and(|next| next != '\n') {
                index += 1;
            }
            comments.push((line, chars[start..index].iter().collect()));
        } else if current == '/' && at(index + 1) == Some('*') {
            comments.push((line, "/*".to_owned()));
            let mut depth = 1;
            index += 2;
            while depth > 0 && at(index).is_some() {
                if at(index) == Some('/') && at(index + 1) == Some('*') {
                    depth += 1;
                    index += 2;
                } else if at(index) == Some('*') && at(index + 1) == Some('/') {
                    depth -= 1;
                    index += 2;
                } else {
                    if at(index) == Some('\n') {
                        line += 1;
                        code.push('\n');
                    }
                    index += 1;
                }
            }
        } else if let Some(hashes) = raw_string(&chars, index) {
            index += 1 + hashes + 1;
            loop {
                match at(index) {
                    None => break,
                    Some('"') if (1..=hashes).all(|offset| at(index + offset) == Some('#')) => {
                        index += 1 + hashes;
                        break;
                    }
                    Some(next) => {
                        if next == '\n' {
                            line += 1;
                            code.push('\n');
                        }
                        index += 1;
                    }
                }
            }
            code.push_str("\"\"");
        } else if current == '"' {
            index += 1;
            loop {
                match at(index) {
                    None => break,
                    Some('"') => {
                        index += 1;
                        break;
                    }
                    Some('\\') => {
                        if at(index + 1) == Some('\n') {
                            line += 1;
                            code.push('\n');
                        }
                        index += 2;
                    }
                    Some(next) => {
                        if next == '\n' {
                            line += 1;
                            code.push('\n');
                        }
                        index += 1;
                    }
                }
            }
            code.push_str("\"\"");
        } else if current == '\'' && at(index + 1) == Some('\\') {
            index += 3;
            while at(index).is_some_and(|next| next != '\'') {
                index += 1;
            }
            index += 1;
            code.push_str("''");
        } else if current == '\'' && at(index + 2) == Some('\'') {
            index += 3;
            code.push_str("''");
        } else {
            if current == '\n' {
                line += 1;
            }
            code.push(current);
            index += 1;
        }
    }
    Scan { code, comments }
}

fn raw_string(chars: &[char], index: usize) -> Option<usize> {
    if chars.get(index) != Some(&'r') {
        return None;
    }
    let before = index
        .checked_sub(1)
        .and_then(|previous| chars.get(previous));
    if before.is_some_and(|previous| {
        (previous.is_alphanumeric() || *previous == '_') && *previous != 'b'
    }) {
        return None;
    }
    let hashes = chars[index + 1..]
        .iter()
        .take_while(|next| **next == '#')
        .count();
    (chars.get(index + 1 + hashes) == Some(&'"')).then_some(hashes)
}

pub fn problems(file: &str, source: &str, pure: bool) -> Vec<String> {
    let scanned = scan(source);
    let mut problems = Vec::new();
    for (line, comment) in &scanned.comments {
        if !comment.starts_with("// SAFETY:") {
            problems.push(format!(
                "{file}:{line} has a comment; say it in a name, a type, a test or docs/"
            ));
        }
    }
    for (number, text) in scanned.code.lines().enumerate() {
        let line = number + 1;
        if LEVELS.iter().any(|level| text.contains(level)) {
            problems.push(format!(
                "{file}:{line} sets a lint level in code; levels live in Cargo.toml"
            ));
        }
        if pure {
            for outside in OUTSIDE.iter().filter(|outside| text.contains(**outside)) {
                problems.push(format!(
                    "{file}:{line} uses {outside} in a pure crate; reach the outside through mergelint-ports, and import std items one path at a time"
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str, pure: bool) -> Vec<String> {
        problems("lib.rs", source, pure)
    }

    #[test]
    fn a_line_comment_and_a_block_comment_are_found_with_their_lines() {
        let source = "fn a() {}\n// why\nfn b() {} // trailing\n/* block\n */\nfn c() {}\n";
        let lines: Vec<String> = found(source, false)
            .iter()
            .map(|problem| problem.split(' ').next().unwrap().to_owned())
            .collect();
        assert_eq!(lines, ["lib.rs:2", "lib.rs:3", "lib.rs:4"]);
    }

    #[test]
    fn only_safety_notes_stay() {
        let source = "//! A crate.\n/// A function.\nfn a() {\n    // SAFETY: checked above\n}\n";
        let lines: Vec<String> = found(source, false)
            .iter()
            .map(|problem| problem.split(' ').next().unwrap().to_owned())
            .collect();
        assert_eq!(lines, ["lib.rs:1", "lib.rs:2"]);
    }

    #[test]
    fn slashes_inside_strings_and_characters_are_not_comments() {
        let source = concat!(
            "const A: &str = \"https://example.com // not a comment\";\n",
            "const B: &str = r#\"a \"quoted\" // part\"#;\n",
            "const C: char = '/';\n",
            "const D: char = '\\'';\n",
            "const E: &[u8] = b\"// bytes\";\n",
            "fn f<'a>(x: &'a str) -> &'a str { x }\n",
        );
        assert!(found(source, false).is_empty());
    }

    #[test]
    fn a_comment_after_a_multi_line_string_keeps_its_line() {
        let source = "const A: &str = \"one\ntwo\";\n// here\n";
        assert_eq!(
            found(source, false),
            ["lib.rs:3 has a comment; say it in a name, a type, a test or docs/"]
        );
    }

    #[test]
    fn a_lint_level_in_code_is_found_but_not_inside_a_string() {
        assert_eq!(found("#[allow(dead_code)]\nfn a() {}\n", false).len(), 1);
        assert_eq!(found("#![expect(unused)]\n", false).len(), 1);
        assert!(found("const A: &str = \"#[allow(dead_code)]\";\n", false).is_empty());
    }

    #[test]
    fn a_pure_crate_cannot_name_the_outside() {
        for outside in [
            "use std::fs;",
            "let now = std::time::Instant::now();",
            "use std::{fmt, fs};",
        ] {
            assert_eq!(found(outside, true).len(), 1, "{outside}");
            assert!(found(outside, false).is_empty(), "{outside}");
        }
        assert!(
            found(
                "use std::fmt;\nuse std::collections::BTreeMap;\nuse std::error::Error;\n",
                true
            )
            .is_empty()
        );
    }
}
