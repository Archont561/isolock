//! Publication budgets, stated as numbers rather than decided in silence.
//!
//! Every budget in this module already existed: the absolute live-tree ceiling, and the
//! reviewed live/history pair a policy carries. What did not exist was any way to see one.
//! `fits` answered a yes or no, so a generation could be one byte from its ceiling with
//! nothing in the output saying so, and a refusal named no budget, no measured size and no
//! headroom. An operator deciding how much history a generation keeps cannot make that
//! decision against a number the tool never prints.
//!
//! A size is counted once per distinct Git object, the same quantity the budgets themselves
//! are checked against, so a reported size can never disagree with the check it describes.

use super::git::{Blob, Publisher, MAX_TREE_BYTES};
use isolock_cas::SHARD_SIZE_BYTES;
use std::collections::BTreeMap;

/// The trees a publication stages a payload into.
const TREES: [&str; 2] = ["cas/", "cas/tools/"];

/// One measured size, stated against the limit that applies to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Usage {
    pub measured: u64,
    pub limit: u64,
}

impl Usage {
    pub fn new(measured: u64, limit: u64) -> Self {
        Self { measured, limit }
    }

    /// Whether the measurement is within its limit, which is the check the budgets make.
    pub fn fits(&self) -> bool {
        self.measured <= self.limit
    }

    /// How much room the limit leaves, or how far it was exceeded.
    ///
    /// The sign is the point: a report that says only `-40.0 MiB of headroom` makes an
    /// operator work out which way the inequality went.
    pub fn headroom(&self) -> i64 {
        i64::try_from(self.limit).unwrap_or(i64::MAX)
            - i64::try_from(self.measured).unwrap_or(i64::MAX)
    }

    /// The sentence that reports this measurement against its limit.
    pub fn describe(&self, what: &str) -> String {
        let headroom = self.headroom();
        let state = if headroom >= 0 {
            format!(
                "{} of headroom",
                bytes(u64::try_from(headroom).unwrap_or_default())
            )
        } else {
            format!("over by {}", bytes(headroom.unsigned_abs()))
        };
        format!(
            "{what}: {} of {} ({state})",
            bytes(self.measured),
            bytes(self.limit)
        )
    }
}

/// Every measurement one publication reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Report {
    /// The bytes the tree occupies, against the absolute ceiling.
    pub live: Usage,
    /// The reviewed live budget, when a policy is in force.
    pub policy_live: Option<Usage>,
    /// The reviewed reachable-object budget, when a policy is in force.
    pub history: Option<Usage>,
    /// What the reachable objects measure, whether or not a policy charges for them.
    pub reachable: Option<u64>,
    /// The largest staged payload, when it exceeded the blob ceiling and had to be split.
    pub sharding: Option<u64>,
}

impl Report {
    /// The measured sizes and limits, one clause per line, for an operator to read.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![self.live.describe("live tree")];
        lines.extend(
            [
                (self.policy_live.as_ref(), "reviewed live budget"),
                (self.history.as_ref(), "reachable history"),
            ]
            .into_iter()
            .filter_map(|(usage, what)| Some(usage?.describe(what))),
        );
        // A payload above the ceiling is published as parts, so the ceiling is not a limit
        // on it and reporting it as "over by" would describe a correct split as a failure.
        // What an operator needs to know is that a restore will reassemble this generation.
        if let Some(largest) = self.sharding {
            lines.push(format!(
                "largest payload {} travels as parts above the {} blob ceiling",
                bytes(largest),
                bytes(SHARD_SIZE_BYTES)
            ));
        }
        lines
    }

    /// Whether every reviewed budget the report covers currently fits.
    ///
    /// The absolute live-tree ceiling is not repeated here: `Publisher::finish` is what
    /// enforces it, and it reports its own refusal.
    pub fn fits(&self) -> bool {
        [self.policy_live.as_ref(), self.history.as_ref()]
            .into_iter()
            .all(|usage| usage.is_none_or(Usage::fits))
    }

    /// The reviewed budgets that do not fit, named so a refusal says which one it was.
    pub fn exceeded(&self) -> Vec<String> {
        [
            (self.policy_live.as_ref(), "reviewed live budget"),
            (self.history.as_ref(), "reachable history"),
        ]
        .into_iter()
        .filter(|(usage, _)| usage.is_some_and(|usage| !usage.fits()))
        .filter_map(|(usage, what)| Some(usage?.describe(what)))
        .collect()
    }

    /// Measures an entry set that is not the staged tree, such as a successor's preview.
    ///
    /// History is reported as the measurement itself, because the caller is describing a
    /// set of entries rather than a repository it could enumerate: an orphan's reachable
    /// objects are exactly these objects.
    #[must_use]
    pub fn of_entries(entries: &BTreeMap<String, Blob>, policy: Option<(u64, u64)>) -> Self {
        let live = unique_bytes(entries);
        let report = Self {
            live: Usage::new(live, MAX_TREE_BYTES),
            policy_live: policy.map(|(limit, _)| Usage::new(live, limit)),
            history: None,
            reachable: Some(live),
            sharding: None,
        };
        match policy {
            Some((live_limit, history_limit)) => report.with_policy(live_limit, history_limit),
            None => report,
        }
    }

    /// Measures one staged generation against the absolute ceiling and, when present, a
    /// reviewed policy.
    ///
    /// # Errors
    /// Returns a message when the reachable-object measurement fails.
    pub fn measure(publisher: &Publisher<'_>, policy: Option<(u64, u64)>) -> Result<Self, String> {
        let live = publisher.live_bytes();
        let report = Self {
            live: Usage::new(live, MAX_TREE_BYTES),
            // Both reviewed budgets stay absent until a policy supplies them. The absolute
            // ceiling bounds the tree and nothing else, which is what the storage guide
            // says an unpoliced publication enforces.
            policy_live: policy.map(|(limit, _)| Usage::new(live, limit)),
            history: None,
            reachable: Some(publisher.history_bytes()?),
            // Named for the operator only where one was actually split: a generation whose
            // largest payload travelled as one blob has no sharding cost to explain.
            sharding: largest_payload(publisher),
        };
        Ok(match policy {
            Some((live_limit, history_limit)) => report.with_policy(live_limit, history_limit),
            None => report,
        })
    }

    /// Attaches the reviewed policy's live and history budgets to a measurement.
    pub fn with_policy(mut self, live: u64, history: u64) -> Self {
        self.policy_live = Some(Usage::new(self.live.measured, live));
        self.history = Some(Usage::new(self.reachable.unwrap_or_default(), history));
        self
    }
}

/// The bytes of an entry set, charging each distinct object once.
fn unique_bytes(entries: &BTreeMap<String, Blob>) -> u64 {
    entries
        .values()
        .map(|blob| (blob.object.as_str(), blob.size))
        .collect::<BTreeMap<_, _>>()
        .values()
        .sum()
}

/// The largest staged payload, when it exceeded the blob ceiling and was split.
///
/// Only a payload that actually had to be sharded is reported: a generation whose largest
/// artifact fitted in one blob has no sharding cost to explain, and saying "0 B of 95.0 MiB"
/// would invent a limit the operator did not hit.
fn largest_payload(publisher: &Publisher<'_>) -> Option<u64> {
    let sizes: BTreeMap<&str, u64> = publisher
        .entries
        .iter()
        .filter(|(path, _)| TREES.iter().any(|tree| path.starts_with(tree)))
        .map(|(path, blob)| (path.as_str(), blob.size))
        .collect();
    let largest = sizes.values().copied().max()?;
    (largest > SHARD_SIZE_BYTES).then_some(largest)
}

/// Formats a byte count in the unit an operator reads, without rounding a nonzero size to zero.
pub(super) fn bytes(count: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if count >= MIB {
        let tenths = count.saturating_mul(10) / MIB;
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else if count >= 1024 {
        format!("{:.1} KiB", count as f64 / 1024.0)
    } else {
        format!("{count} B")
    }
}

/// Formats a byte count exactly, for messages that compare two sizes.
///
/// [`bytes`] rounds to tenths of a MiB, which is right for a budget readout and wrong for a
/// refusal: a file one byte over a 512 MiB ceiling then reads "up to 512.0 MiB; this one is
/// 512.0 MiB", which contradicts itself and does not say how far over the file is.
pub(super) fn exact_bytes(count: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    let (whole, remainder) = (count / MIB, count % MIB);
    if whole == 0 {
        return format!("{count} B");
    }
    let tenths = remainder.saturating_mul(10) / MIB;
    let fraction = remainder - tenths * MIB / 10;
    if fraction == 0 {
        format!("{whole}.{tenths} MiB")
    } else {
        // Name the remainder in bytes so two sizes cannot render identically.
        format!("{whole}.{tenths} MiB ({count} bytes)")
    }
}
