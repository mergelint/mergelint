use mergelint_config::{REFERENCE, parse};

#[test]
fn the_reference_is_a_file_that_parses_and_names_every_key_one_can_hold() {
    parse(REFERENCE).unwrap();
    let unknown_in = [
        "zzz = 1\n",
        "[checks.test]\nzzz = 1\n",
        "[checks.test]\nrun = \"x\"\nwhen = { zzz = 1 }\n",
        "[rule.\"team/x\"]\nzzz = 1\n",
        "[rule.\"team/x\"]\nsummary = \"x\"\nrequire = { zzz = 1 }\n",
        "[[verify]]\nzzz = 1\n",
        "[records]\nzzz = 1\n",
        "[land]\nzzz = 1\n",
        "[forge]\nzzz = 1\n",
        "[oracle]\nzzz = 1\n",
        "[budget]\nzzz = 1\n",
    ];
    for text in unknown_in {
        let refused = parse(text).unwrap_err().to_string();
        let (_, expected) = refused
            .split_once("expected")
            .unwrap_or_else(|| panic!("{refused}"));
        let keys: Vec<&str> = expected.split('`').skip(1).step_by(2).collect();
        assert!(!keys.is_empty(), "{refused}");
        for key in keys {
            let named = [
                format!("\n{key} = "),
                format!("{{ {key} = "),
                format!("[{key}]"),
                format!("[{key}."),
                format!("[[{key}]]"),
            ];
            assert!(
                named.iter().any(|named| REFERENCE.contains(named.as_str())),
                "the reference does not name {key}"
            );
        }
    }
}

fn marked_required(key: &str) -> bool {
    let lines: Vec<&str> = REFERENCE.lines().collect();
    let named = lines.iter().position(|line| {
        line.trim_start().starts_with(&format!("{key} =")) || line.contains(&format!("{{ {key} ="))
    });
    let Some(named) = named else {
        return false;
    };
    lines[..named]
        .iter()
        .rev()
        .take_while(|line| line.starts_with('#'))
        .any(|line| line.contains("Required"))
}

#[test]
fn the_reference_marks_every_key_the_file_cannot_do_without_and_no_other() {
    let empty_in = [
        "[checks.test]\n",
        "[checks.test]\nrun = \"x\"\nwhen = {}\n",
        "[rule.\"team/x\"]\n",
        "[[verify]]\n",
        "[forge]\n",
        "[oracle]\n",
    ];
    for text in empty_in {
        let refused = parse(text).unwrap_err().to_string();
        let (_, missing) = refused
            .split_once("missing field `")
            .unwrap_or_else(|| panic!("{refused}"));
        let key = missing.split('`').next().unwrap_or_default();
        assert!(marked_required(key), "the reference does not mark {key}");
    }
    let lines: Vec<&str> = REFERENCE.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let marked = lines[..at]
            .iter()
            .rev()
            .take_while(|line| line.starts_with('#'))
            .any(|line| line.contains("Required"));
        if !marked || line.starts_with('#') || line.starts_with('[') || line.is_empty() {
            continue;
        }
        let without: String = lines
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != at)
            .map(|(_, line)| format!("{line}\n"))
            .collect();
        assert!(parse(&without).is_err(), "the file does without {line}");
    }
}
