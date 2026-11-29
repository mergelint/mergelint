pub fn problems(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut open = false;
    for (index, line) in text.lines().enumerate() {
        let fenced = line.trim_start_matches(' ');
        if line.len() - fenced.len() > 3 || !fenced.starts_with("```") {
            continue;
        }
        if !open {
            open = true;
        } else if fenced.trim_start_matches('`').trim().is_empty() {
            open = false;
        } else {
            problems.push(format!(
                "{file}:{} has text after the fence that should close the block above, so the block runs on; put the fence on a line of its own",
                index + 1
            ));
        }
    }
    if open {
        problems.push(format!("{file} ends inside a block of code"));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_closed_on_a_line_of_its_own_is_fine_whatever_its_language() {
        let page = "text\n\n```toml\na = 1\n```\n\nmore\n\n```\nplain\n  ```\n";
        assert!(problems("page.md", page).is_empty());
    }

    #[test]
    fn text_after_a_closing_fence_and_a_block_never_closed_are_found_with_their_lines() {
        let page = "```text\nout\n``` then a sentence\nstill code\n```\n";
        assert_eq!(
            problems("page.md", page),
            [
                "page.md:3 has text after the fence that should close the block above, so the block runs on; put the fence on a line of its own"
            ]
        );
        assert_eq!(
            problems("page.md", "```\nnever closed\n"),
            ["page.md ends inside a block of code"]
        );
    }

    #[test]
    fn a_fence_indented_four_spaces_or_written_inside_a_line_is_not_a_fence() {
        let page = "a `` ``` `` inside a line\n\n    ```\n    indented code\n";
        assert!(problems("page.md", page).is_empty());
    }
}
