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
