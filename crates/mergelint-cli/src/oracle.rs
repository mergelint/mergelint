use crate::note;
use mergelint_adapter_jev::{Jev, SERVICE};
use mergelint_config::Config;
use mergelint_ports::Oracle;
use std::time::Duration;

pub const KEY: &str = "TYPESAFE_API_KEY";
const MODEL: &str = "jev-latest";

pub fn of(config: &Config) -> Result<Option<Jev>, String> {
    let Some(named) = &config.oracle else {
        return Ok(None);
    };
    if named.name != "jev" {
        return Err(format!(
            "mergelint.toml: [oracle] uses {}, and the only oracle in this build is jev",
            named.name
        ));
    }
    let Some(key) = std::env::var(KEY).ok().filter(|key| !key.is_empty()) else {
        note(&format!(
            "mergelint: [oracle] is set and {KEY} is not, so rules that ask a question are not judged\n"
        ));
        return Ok(None);
    };
    Ok(Some(Jev::new(
        named.url.as_deref().unwrap_or(SERVICE),
        named.model.as_deref().unwrap_or(MODEL),
        &key,
        Duration::from_secs(30),
    )))
}

pub fn port(jev: &Option<Jev>) -> Option<&dyn Oracle> {
    jev.as_ref().map(|jev| jev as &dyn Oracle)
}
