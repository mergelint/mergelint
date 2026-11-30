use super::*;
use mergelint_ports::{Asset, Release, Releases};

impl Releases for Github {
    fn latest(&self) -> Result<Release, SourceError> {
        let at = self.here()?;
        let release = self
            .transport
            .get(&format!("repos/{}/{}/releases/latest", at.owner, at.name))?;
        let tag = release["tag_name"].as_str().ok_or_else(|| {
            SourceError(format!(
                "{}/{} has no release to install",
                at.owner, at.name
            ))
        })?;
        let assets = release["assets"]
            .as_array()
            .map(|assets| {
                assets
                    .iter()
                    .filter_map(|asset| {
                        Some(Asset {
                            name: asset["name"].as_str()?.to_owned(),
                            id: asset["id"].as_u64()?,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Release {
            tag: tag.to_owned(),
            assets,
        })
    }

    fn download(&self, asset: &Asset) -> Result<Vec<u8>, SourceError> {
        let at = self.here()?;
        self.transport.download(&format!(
            "repos/{}/{}/releases/assets/{}",
            at.owner, at.name, asset.id
        ))
    }
}
