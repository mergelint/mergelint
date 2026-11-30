use mergelint_ports::{Installer, LocalError};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binary {
    path: PathBuf,
}

impl Binary {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Installer for Binary {
    fn install(&self, binary: &[u8], sha256: &str, version: &str) -> Result<String, LocalError> {
        let shown = self.path.display();
        let digest = hex(&Sha256::digest(binary));
        if digest != sha256 {
            return Err(LocalError(format!(
                "the download's SHA-256 is {digest}, not {sha256} as the release says; nothing was installed"
            )));
        }
        let folder = self.path.parent().ok_or_else(|| {
            LocalError(format!("{shown} is in no folder, so it cannot be replaced"))
        })?;
        let fresh = folder.join(format!(".mergelint-{version}-{}", std::process::id()));
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(&fresh)
            .and_then(|mut file| file.write_all(binary).and_then(|()| file.sync_all()))
            .and_then(|()| fs::set_permissions(&fresh, fs::Permissions::from_mode(0o755)));
        if let Err(error) = written {
            let _ = fs::remove_file(&fresh);
            return Err(LocalError(format!(
                "the new version could not be written next to {shown}: {error}; install it where you may write, or with the rights to write there"
            )));
        }
        let answered = Command::new(&fresh)
            .arg("--version")
            .stdin(Stdio::null())
            .output();
        let said = answered
            .as_ref()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default();
        if said != format!("mergelint {version}") {
            let _ = fs::remove_file(&fresh);
            let why = match answered {
                Ok(_) => format!("it says \"{said}\""),
                Err(error) => format!("it does not run: {error}"),
            };
            return Err(LocalError(format!(
                "the download is not mergelint {version}, {why}; nothing was installed"
            )));
        }
        fs::rename(&fresh, &self.path).map_err(|error| {
            let _ = fs::remove_file(&fresh);
            LocalError(format!(
                "{shown} could not be replaced: {error}; nothing was installed"
            ))
        })?;
        Ok(shown.to_string())
    }
}
