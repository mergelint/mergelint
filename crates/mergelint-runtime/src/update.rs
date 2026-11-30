use mergelint_ports::{Asset, Installer, LocalError, Release, Releases, SourceError};
use std::error::Error;
use std::fmt;

const SUMS: &str = "SHA256SUMS";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    Newest(String),
    Available {
        now: String,
        out: String,
    },
    Installed {
        from: String,
        to: String,
        at: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Source(SourceError),
    Local(LocalError),
    Unversioned(String),
    Unbuilt { version: String, asset: String },
    Unsummed { version: String, asset: String },
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => write!(formatter, "{error}"),
            Self::Local(error) => write!(formatter, "{error}"),
            Self::Unversioned(tag) => write!(
                formatter,
                "the newest release is tagged {tag}, which is not a version such as v1.2.3"
            ),
            Self::Unbuilt { version, asset } => write!(
                formatter,
                "the release of {version} has no {asset}, so there is nothing built for this machine"
            ),
            Self::Unsummed { version, asset } => write!(
                formatter,
                "the release of {version} gives no checksum for {asset} in {SUMS}, so it is not installed"
            ),
        }
    }
}

impl Error for UpdateError {}

fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim_start_matches('v').split('.');
    let mut next = || parts.next().and_then(|part| part.parse::<u64>().ok());
    let found = (next()?, next()?, next()?);
    parts.next().is_none().then_some(found)
}

fn sum_of(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == asset
            && sum.len() == 64
            && sum.chars().all(|letter| letter.is_ascii_hexdigit()))
        .then(|| sum.to_ascii_lowercase())
    })
}

fn named<'a>(release: &'a Release, name: &str) -> Option<&'a Asset> {
    release.assets.iter().find(|asset| asset.name == name)
}

pub fn update(
    releases: &dyn Releases,
    installer: &dyn Installer,
    now: &str,
    target: &str,
    install: bool,
) -> Result<Updated, UpdateError> {
    let release = releases.latest().map_err(UpdateError::Source)?;
    let out = release.tag.trim_start_matches('v').to_owned();
    let newest =
        version(&release.tag).ok_or_else(|| UpdateError::Unversioned(release.tag.clone()))?;
    if version(now).is_some_and(|this| this >= newest) {
        return Ok(Updated::Newest(now.to_owned()));
    }
    let wanted = format!("mergelint-{target}");
    let unbuilt = || UpdateError::Unbuilt {
        version: out.clone(),
        asset: wanted.clone(),
    };
    let binary = named(&release, &wanted).ok_or_else(unbuilt)?;
    let unsummed = || UpdateError::Unsummed {
        version: out.clone(),
        asset: wanted.clone(),
    };
    let sums = named(&release, SUMS).ok_or_else(unsummed)?;
    let sums = releases.download(sums).map_err(UpdateError::Source)?;
    let sum = sum_of(&String::from_utf8_lossy(&sums), &wanted).ok_or_else(unsummed)?;
    if !install {
        return Ok(Updated::Available {
            now: now.to_owned(),
            out,
        });
    }
    let bytes = releases.download(binary).map_err(UpdateError::Source)?;
    let at = installer
        .install(&bytes, &sum, &out)
        .map_err(UpdateError::Local)?;
    Ok(Updated::Installed {
        from: now.to_owned(),
        to: out,
        at,
    })
}
