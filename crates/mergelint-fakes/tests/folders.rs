use mergelint_fakes::fresh_folder;
use std::thread;

#[test]
fn a_folder_one_test_made_is_refused_to_another_and_given_again_to_the_first() {
    let root = env!("CARGO_TARGET_TMPDIR");
    let mine = fresh_folder(root, "claimed-by-one").unwrap();
    assert!(mine.is_dir());
    assert_eq!(fresh_folder(root, "claimed-by-one").unwrap(), mine);
    let refused = thread::spawn(move || {
        let first = fresh_folder(root, "claimed-by-one").map(|_| ());
        let again = fresh_folder(root, "claimed-by-one").map(|_| ());
        assert!(
            again.is_err(),
            "a refused test does not take the folder over"
        );
        first
    })
    .join()
    .unwrap()
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "two tests use the folder claimed-by-one; give each test folders of its own, since tests run at once"
    );
}
