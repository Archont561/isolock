//! Load one resolved legacy plan/CAS snapshot; never consult process configuration.

use crate::application::ports::SessionSettings;
use isolock_cas::InMemoryCas;
use isolock_plan::AirlockPlan;
use std::fs;

pub fn load(config: &SessionSettings) -> Result<(AirlockPlan, InMemoryCas), String> {
    let plan = plan(config)?;
    let cas = cas_from(config, &plan)?;
    Ok((plan, cas))
}

/// Reads the plan without reading a byte of payload.
///
/// A caller that only needs the artifact list — a drift audit asks whether each payload is
/// present, not what it contains — should not pay to load hundreds of megabytes into memory
/// to find out.
///
/// # Errors
/// Returns the same messages [`load`] does for a missing (when required) or invalid plan.
pub fn plan(config: &SessionSettings) -> Result<AirlockPlan, String> {
    let plan: AirlockPlan = match fs::read(&config.plan) {
        Ok(contents) => serde_json::from_slice(&contents)
            .map_err(|error| format!("invalid plan {}: {error}", config.plan.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !config.require_plan => {
            AirlockPlan::new()
        }
        Err(error) => {
            return Err(format!(
                "cannot read plan {}: {error}",
                config.plan.display()
            ))
        }
    };
    Ok(plan)
}

/// Loads every blob the given plan names, skipping the ones this CAS does not hold.
///
/// A missing blob is not an error: the proxy answers a request for it with a miss, which
/// is exactly the legacy behaviour and keeps a partial snapshot usable.
pub fn cas(config: &SessionSettings, plan: &AirlockPlan) -> Result<InMemoryCas, String> {
    cas_from(config, plan)
}

fn cas_from(config: &SessionSettings, plan: &AirlockPlan) -> Result<InMemoryCas, String> {
    let mut cas = InMemoryCas::new();
    for artifact in plan.artifacts() {
        let path = config.cas_dir.join(artifact.digest.sharded_path());
        match fs::read(&path) {
            Ok(bytes) => cas
                .insert(artifact.digest.clone(), bytes)
                .map_err(|error| format!("invalid CAS blob {}: {error}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("cannot read CAS blob {}: {error}", path.display())),
        }
    }
    Ok(cas)
}
