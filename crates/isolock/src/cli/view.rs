//! Renders application outcomes as the exact text an operator already expects.
//!
//! Every string here is a compatibility contract: the CLI contract tests assert these lines.

use crate::application::ports::CollectionReport;
use crate::application::use_cases::{
    ConfigurationOutcome, ExecOutcome, FetchOutcome, IngestPinsOutcome, InitOutcome, PlanOutcome,
    SeedOutcome, SeedPin, SeedPinsOutcome, SyncOutcome,
};
use std::fmt::Write as _;
use std::path::Path;

/// Renders a configuration outcome.
#[must_use]
pub fn configuration(outcome: &ConfigurationOutcome) -> String {
    outcome.text.clone()
}

/// Renders a plan outcome.
///
/// The returned string is what the CLI prints; a drift report in CI mode is returned as an
/// error by the caller.
#[must_use]
pub fn plan(outcome: &PlanOutcome, ci: bool) -> String {
    match outcome {
        PlanOutcome::Planned {
            profile,
            platform,
            digest,
            alias,
            missing,
            omitted,
        } => {
            let mut text = format!("Profile {profile}/{platform}: {digest}\nplan: {alias}");
            for name in omitted {
                // Named rather than counted: the operator needs to know which package is absent
                // to judge whether the profile is still the one they wanted.
                let _ = write!(
                    text,
                    "\nworkspace package {name} is not in the payload: it has no digest to verify and was declared omitted"
                );
            }
            if *missing > 0 {
                // Writing into the buffer avoids a second, discarded allocation.
                let _ = write!(
                    text,
                    "\n{missing} selected artifact(s) are not yet in CAS; use fetch or ingest the reviewed originals"
                );
            }
            text
        }
        PlanOutcome::Checked { profile, platform } => {
            format!("Profile {profile}/{platform}: locked inputs match; ALL DEPENDENCIES SATISFIED")
        }
        PlanOutcome::AirlockInSync => format!(
            "Verdict: ALL DEPENDENCIES SATISFIED\nisolock plan [mode: {}]: lockfile is clean and in-sync with CAS",
            if ci { "ci" } else { "workstation" }
        ),
        PlanOutcome::AirlockDrift { text } => format!(
            "Verdict: DRIFT DETECTED\nPlan mode: {}\n{text}",
            if ci { "ci" } else { "workstation" }
        ),
    }
}

/// Whether the rendered plan outcome must fail the command in CI mode.
#[must_use]
pub fn plan_fails_ci(outcome: &PlanOutcome, ci: bool) -> bool {
    ci && matches!(outcome, PlanOutcome::AirlockDrift { .. })
}

/// Renders a fetch outcome.
#[must_use]
pub fn fetch(outcome: &FetchOutcome) -> String {
    format!(
        "Profile {}/{}: selected closure is verified in CAS",
        outcome.profile, outcome.platform
    )
}

/// Renders a sync outcome.
#[must_use]
pub fn sync(outcome: &SyncOutcome) -> String {
    let mut report = format!(
        "Profile {}/{} ready: {}\nActivate: . .isolock/activate/{}-{}",
        outcome.profile, outcome.platform, outcome.prefix, outcome.profile, outcome.platform
    );
    // Printed under the ready line rather than as a tail note: the point is that the operator
    // reads it before trusting the profile, and a line after the activation command is the one
    // they copy and move on from.
    for warning in &outcome.warnings {
        let _ = write!(report, "\nWarning: {warning}");
    }
    report
}

/// Renders an export outcome.
#[must_use]
pub fn export(profile: &str, platform: &str) -> String {
    format!("Exported selected profile {profile}/{platform}")
}

/// Renders an `init` outcome: what was written and what the next step is.
#[must_use]
pub fn init(outcome: &InitOutcome, seed: &SeedPin) -> String {
    let mut lines = vec![format!(
        "Scaffolded {}; review every pin before relying on it.",
        outcome.written.join(", ")
    )];
    if outcome
        .skipped
        .iter()
        .any(|name| name == crate::application::use_cases::init::MANIFEST_FILE)
    {
        // Two different reasons, and the operator's next step differs between them, so the
        // message says which one applied rather than leaving a missing file to be noticed.
        lines.push(format!(
            "\nWrote no {}: it lists the originals `ingest` may import, and none has been \n\
             reviewed yet. Add a record for each artifact you pin, then `isolock ingest`.",
            crate::application::use_cases::init::MANIFEST_FILE
        ));
    }
    if outcome
        .skipped
        .iter()
        .any(|name| name == crate::application::use_cases::init::CONFIG_FILE)
    {
        lines.push("Wrote no isolock.toml: there was nothing truthful to put in it.".into());
    }
    if outcome
        .written
        .iter()
        .any(|name| name == crate::application::use_cases::init::MANIFEST_FILE)
    {
        // The one pin in the manifest is the running executable, because it is the only
        // artifact whose bytes the project already holds. Say that, so a reviewer knows
        // the record is derived rather than invented, and knows to add their own.
        // Ingestion addresses each pin by basename inside one directory, and the executable
        // this pinned is wherever the operator ran it from -- not the project being
        // scaffolded. Without saying so, the next verb in the documented loop fails on a
        // path the operator never chose.
        lines.push(
            "The manifest pins the running isolock executable, the one artifact whose \n\
             bytes are already on disk; add every other original before ingesting."
                .into(),
        );
    }
    // Always true, whether or not a pin was written: the digest `init` computed is of the
    // binary that is running, and that binary is outside the project being scaffolded. An
    // operator needs the path to stage it, and to point `ingest` at it.
    if let Some(directory) = Path::new(&seed.source.trim_start_matches("file://")).parent() {
        lines.push(format!(
            "The bytes behind that digest are this machine's, at {}; copy them next to the \n\
             manifest and run `isolock ingest --artifacts {}`.",
            directory.display(),
            directory.display()
        ));
    }
    if outcome
        .skipped
        .iter()
        .any(|name| name == crate::application::use_cases::init::MANIFEST_FILE)
    {
        lines.push(format!(
            "The seed this profile would pin is {} (sha256 {}…), and its bytes are this \n\
             machine's. Re-run with `--seed-source <url>` so the pin names somewhere another \n\
             machine can fetch it from.",
            seed.filename,
            &seed.digest.as_str()[..16]
        ));
    }
    if seed.exceeds_acquisition_limit() {
        // A debug build is several times a release one. Pinning it produces a manifest the
        // next step is guaranteed to refuse, so say so now rather than after an ingest
        // that fails on bytes this command chose.
        lines.push(format!(
            "Warning: this executable is {}, above the {} ingest ceiling; the pin is \n\
             truthful but `isolock ingest` will refuse it. Re-run init from a release build.",
            size(seed.size),
            size(isolock_core::MAX_ORIGINAL_BYTES)
        ));
    }
    lines.join("\n")
}

/// A byte count in the unit a reader compares against the limit.
fn size(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    let tenths = bytes.saturating_mul(10) / MIB;
    format!("{}.{} MiB", tenths / 10, tenths % 10)
}

/// Renders a derived ingestion manifest, plus what it could not represent.
#[must_use]
pub fn ingest_pins(outcome: &IngestPinsOutcome, manifest: &str, manifest_only: bool) -> String {
    // The explanation is written once and then placed, because only the destination differs
    // between the two modes: a terminal wants it before and after the JSON, a redirect wants
    // the JSON and nothing else.
    let mut report = format!(
        "Reviewed ingestion manifest for {}/{}: {} record(s).",
        outcome.profile,
        outcome.platform,
        outcome.pins.len(),
    );
    let mut footer = format!(
        "Write it to {} and review every record before ingesting.",
        crate::application::use_cases::init::MANIFEST_FILE,
    );
    if !outcome.skipped.is_empty() {
        // Reported, never silent: a manifest that omitted plan records without saying so
        // would read as the whole plan.
        let _ = write!(
            footer,
            "\n\nNot importable and therefore not pinned: {}. A seed or runtime with no public \
             HTTPS source is provisioned from platform-tools instead; one pinned to a release \
             URL is recorded as `generic` and published like any other reviewed original.",
            outcome.skipped.join(", ")
        );
    }
    if manifest_only {
        // stdout carries the manifest alone. A redirection that fails downstream cannot be
        // traced back to the line the tool printed above the brace, so nothing is printed
        // above the brace.
        eprintln!("{report}");
        eprintln!("{footer}");
        return format!("{}\n", manifest.trim_end());
    }
    let _ = write!(report, "\n\n{}\n\n{footer}", manifest.trim_end());
    report
}

/// Renders a seed-manifest outcome.
#[must_use]
pub fn seed(outcome: &SeedOutcome) -> String {
    format!("POSIX bootstrap manifest: {}", outcome.manifest)
}

/// Renders derived pins, plus the block a reviewer pastes into the configuration.
#[must_use]
pub fn seed_pins(outcome: &SeedPinsOutcome) -> String {
    let mut text = format!(
        "Derived {} pin(s) for {}/{}; every digest was verified in CAS.\n",
        outcome.pins, outcome.profile, outcome.platform
    );
    if let Some(path) = &outcome.written {
        let _ = write!(text, "\nWrote {path}.\n");
        if !outcome.moved.is_empty() {
            let _ = write!(
                text,
                "Moved {} into platform-tools: a seed declared in both places is the same key \n\
                 twice, and the profile-level copy would collide with the derived one.\n",
                outcome.moved.join(", ")
            );
        }
    }
    let _ = write!(text, "\n{}", outcome.text);
    text
}

/// Renders a collection report.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when the report cannot be serialized.
pub fn collection(report: &CollectionReport) -> crate::application::UseCaseResult<String> {
    report.render()
}

/// Renders the child status warning line, if the session reported one.
#[must_use]
pub fn shutdown_warning(outcome: &ExecOutcome) -> Option<String> {
    outcome
        .shutdown_warning
        .as_ref()
        .map(|warning| warning.line())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::use_cases::PlanOutcome;

    #[test]
    fn a_fresh_plan_reports_digest_alias_and_missing_count() {
        let text = plan(
            &PlanOutcome::Planned {
                profile: "dev".into(),
                platform: "linux-64".into(),
                digest: "abc".into(),
                alias: ".isolock/plans/dev-linux-64.lock".into(),
                missing: 2,
                omitted: Vec::new(),
            },
            false,
        );
        assert_eq!(
            text,
            "Profile dev/linux-64: abc\nplan: .isolock/plans/dev-linux-64.lock\n2 selected artifact(s) are not yet in CAS; use fetch or ingest the reviewed originals"
        );
    }

    #[test]
    fn a_clean_plan_has_no_missing_artifact_line() {
        let text = plan(
            &PlanOutcome::Planned {
                profile: "dev".into(),
                platform: "linux-64".into(),
                digest: "abc".into(),
                alias: "plan".into(),
                missing: 0,
                omitted: Vec::new(),
            },
            false,
        );
        assert!(!text.contains("not yet in CAS"));
    }

    #[test]
    fn the_legacy_verdict_reports_the_mode() {
        let ci = plan(&PlanOutcome::AirlockInSync, true);
        assert!(ci.contains("[mode: ci]"));
        assert!(ci.contains("Verdict: ALL DEPENDENCIES SATISFIED"));
        let local = plan(&PlanOutcome::AirlockInSync, false);
        assert!(local.contains("[mode: workstation]"));
    }

    #[test]
    fn drift_reports_the_mode_and_fails_only_in_ci() {
        let outcome = PlanOutcome::AirlockDrift {
            text: "Missing packages:\n- demo==1.0.0 (cargo)".into(),
        };
        assert!(
            plan(&outcome, false).starts_with("Verdict: DRIFT DETECTED\nPlan mode: workstation")
        );
        assert!(!plan_fails_ci(&outcome, false));
        assert!(plan_fails_ci(&outcome, true));
    }

    #[test]
    fn a_collection_report_renders_the_reviewed_json_document() {
        let text = collection(&CollectionReport {
            roots: vec!["dev".into()],
            retained: vec!["aa".into()],
            reclaimable: vec![],
            bytes: 0,
            applied: false,
        })
        .expect("serializable");
        assert!(text.contains("\"roots\": ["));
        assert!(text.contains("\"applied\": false"));
    }

    #[test]
    fn sync_reports_the_activation_command() {
        let text = sync(&SyncOutcome {
            profile: "dev".into(),
            platform: "linux-64".into(),
            prefix: "/tmp/prefix".into(),
            transferred: 0,
            warnings: Vec::new(),
        });
        assert_eq!(
            text,
            "Profile dev/linux-64 ready: /tmp/prefix\nActivate: . .isolock/activate/dev-linux-64"
        );
    }
}
