use mergelint_engine::{Registry, RegistryError};

pub fn registry() -> Result<Registry, RegistryError> {
    Registry::with([
        mergelint_plugin_mergelint::plugin(),
        mergelint_plugin_pstack::plugin(),
    ])
}
