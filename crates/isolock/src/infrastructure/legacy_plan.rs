//! Diffs the legacy `plan.json` against local CAS bytes behind the [`LegacyPlan`] port.

use crate::application::ports::{DriftState, LegacyPlan, SessionSettings, UseCaseResult};
use crate::configuration::ConfigurationError;
use crate::infrastructure::execution;
use isolock_plan::{
    check_plan_drift, format_dispatch_commands, missing_artifacts, AirlockPlan, PlanDrift,
};
use std::path::Path;

/// The reviewed legacy plan and the CAS directory it is checked against.
pub struct WorkspacePlan {
    session: SessionSettings,
}

impl WorkspacePlan {
    /// Binds the adapter to one resolved execution configuration projection.
    #[must_use]
    pub fn new(session: SessionSettings) -> Self {
        Self { session }
    }
}

impl LegacyPlan for WorkspacePlan {
    fn exists(&self) -> bool {
        self.session.plan.exists()
    }

    fn path(&self) -> String {
        self.session.plan.display().to_string()
    }

    fn drift(&self) -> UseCaseResult<DriftState> {
        let expected: AirlockPlan =
            execution::inputs::plan(&self.session).map_err(ConfigurationError::new)?;
        let current = available_in_cas(&expected, &self.session.cas_dir)?;
        match check_plan_drift(&expected, &current) {
            PlanDrift::InSync => Ok(DriftState::InSync),
            PlanDrift::DriftDetected {
                missing: missing_names,
                mismatched_digests,
            } => {
                let missing = missing_artifacts(&expected, &current);
                let commands =
                    format_dispatch_commands(&missing).map_err(ConfigurationError::new)?;
                let mut labels = Vec::new();
                if !missing_names.is_empty() {
                    labels = missing
                        .iter()
                        .map(|artifact| {
                            format!(
                                "{}=={} ({})",
                                artifact.name,
                                artifact.version,
                                artifact.registry.as_str()
                            )
                        })
                        .collect();
                }
                Ok(DriftState::Drift {
                    missing: labels,
                    mismatched_digests,
                    commands,
                })
            }
        }
    }
}

/// The artifacts whose bytes this CAS directory actually holds, verified.
///
/// Presence is asked of the directory rather than of an in-memory map, for two reasons. The
/// map was only ever used to answer `contains`, and building it read every payload into RAM —
/// which for one published generation was hundreds of megabytes spent to learn nothing. More
/// importantly, a payload above the Git blob ceiling is stored as parts plus a manifest, and a
/// whole-blob lookup reports it missing: `rust-1.100.0` was published correctly as three parts
/// and the audit called it absent, failing a healthy generation.
fn available_in_cas(expected: &AirlockPlan, directory: &Path) -> UseCaseResult<AirlockPlan> {
    let mut current = AirlockPlan::new();
    for (artifact, metadata) in expected.artifacts_with_metadata() {
        if isolock_cas::verified_payload(directory, &artifact.digest)
            .map_err(|error| ConfigurationError::new(error.to_string()))?
        {
            current.add_with_metadata(artifact.clone(), metadata.clone());
        }
    }
    Ok(current)
}
