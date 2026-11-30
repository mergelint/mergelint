use mergelint_ports::{Asset, Installer, LocalError, Release, Releases, SourceError};
use mergelint_runtime::{UpdateError, Updated, update};
use std::cell::RefCell;

#[derive(Debug)]
struct Shelf {
    tag: String,
    sums: String,
}

impl Releases for Shelf {
    fn latest(&self) -> Result<Release, SourceError> {
        Ok(Release {
            tag: self.tag.clone(),
            assets: vec![
                Asset {
                    name: "mergelint-x86_64-unknown-linux-musl".to_owned(),
                    id: 1,
                },
                Asset {
                    name: "SHA256SUMS".to_owned(),
                    id: 2,
                },
            ],
        })
    }

    fn download(&self, asset: &Asset) -> Result<Vec<u8>, SourceError> {
        Ok(match asset.id {
            2 => self.sums.clone().into_bytes(),
            _ => b"binary".to_vec(),
        })
    }
}

#[derive(Debug, Default)]
struct Kept {
    given: RefCell<Vec<(String, String)>>,
}

impl Installer for Kept {
    fn install(&self, _: &[u8], sha256: &str, version: &str) -> Result<String, LocalError> {
        self.given
            .borrow_mut()
            .push((sha256.to_owned(), version.to_owned()));
        Ok("/usr/local/bin/mergelint".to_owned())
    }
}

const TARGET: &str = "x86_64-unknown-linux-musl";

fn shelf(tag: &str, sums: &str) -> Shelf {
    Shelf {
        tag: tag.to_owned(),
        sums: sums.to_owned(),
    }
}

#[test]
fn versions_are_compared_as_numbers_and_a_tag_that_is_no_version_is_refused() {
    let kept = Kept::default();
    let sum = "a".repeat(64);
    let sums = format!("{sum}  mergelint-{TARGET}\n");
    assert_eq!(
        update(&shelf("v0.10.0", &sums), &kept, "0.9.0", TARGET, false).unwrap(),
        Updated::Available {
            now: "0.9.0".to_owned(),
            out: "0.10.0".to_owned()
        }
    );
    assert_eq!(
        update(&shelf("v0.9.0", &sums), &kept, "0.10.0", TARGET, true).unwrap(),
        Updated::Newest("0.10.0".to_owned())
    );
    assert_eq!(
        update(&shelf("nightly", &sums), &kept, "0.1.0", TARGET, true).unwrap_err(),
        UpdateError::Unversioned("nightly".to_owned())
    );
    assert!(kept.given.borrow().is_empty());
}

#[test]
fn the_checksum_is_the_one_on_the_line_naming_this_machines_binary() {
    let kept = Kept::default();
    let sums = format!(
        "{}  install.sh\n{} *mergelint-{TARGET}\n",
        "b".repeat(64),
        "C".repeat(64)
    );
    assert_eq!(
        update(&shelf("v1.0.0", &sums), &kept, "0.1.0", TARGET, true).unwrap(),
        Updated::Installed {
            from: "0.1.0".to_owned(),
            to: "1.0.0".to_owned(),
            at: "/usr/local/bin/mergelint".to_owned()
        }
    );
    assert_eq!(*kept.given.borrow(), [("c".repeat(64), "1.0.0".to_owned())]);
    let unsummed = update(
        &shelf("v1.0.0", &format!("{}  install.sh\n", "b".repeat(64))),
        &kept,
        "0.1.0",
        TARGET,
        true,
    )
    .unwrap_err();
    assert_eq!(
        unsummed.to_string(),
        format!(
            "the release of 1.0.0 gives no checksum for mergelint-{TARGET} in SHA256SUMS, so it is not installed"
        )
    );
    assert_eq!(kept.given.borrow().len(), 1);
}
