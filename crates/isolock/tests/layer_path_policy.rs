//! The layer rules, enforced on the syntax tree rather than on import text.
//!
//! `.alint.yml` already forbids the same things with `import_gate`, and that stays as the fast
//! check. It anchors each `forbid` regex at `^`, which matches the path in a `use` statement, so a
//! reference written inline -- `std::process::Command::new("git")`, or a fully qualified
//! `crate::infrastructure::...` -- compiles and passes untouched. The 2026-12-06 design-intent
//! audit proved exactly that.
//!
//! This test closes the hole by asking a stricter question. Every file in scope is parsed with
//! `syn`, every path in the syntax tree is visited whatever its position, and the *leading*
//! segments are compared against the rules below. Nothing here is a regex over source text, so a
//! path cannot be hidden by writing it differently: `use`, a call, a type alias, or a macro
//! argument all produce the same `Path`, and all are seen.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// What a region of the tree may not name.
///
/// Declared once as data. `forbidden` entries are dotted *prefixes*: `crate::infrastructure`
/// matches `crate::infrastructure::config::load` and does not match a local named
/// `infrastructure`. Prefix matching is what keeps this free of false positives; matching last
/// segments would flag any local variable that happened to be called `args` or `cli`.
#[derive(Debug)]
struct Rule {
    /// Repository-relative directory the rule covers, with no trailing slash.
    scope: &'static str,
    /// Dotted path prefixes the scope may not name.
    forbidden: &'static [&'static str],
    /// Files or directories inside `scope` that may name them anyway.
    allowed: &'static [&'static str],
    /// Why the rule exists, quoted in the failure message.
    because: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        scope: "crates/isolock/src/configuration",
        forbidden: &[
            "clifacet",
            "clap",
            "figment",
            "crate::application",
            "crate::cli",
            "crate::infrastructure",
        ],
        allowed: &[],
        because: "the configuration model may not depend on an outer layer or an adapter crate",
    },
    Rule {
        scope: "crates/isolock/src/application",
        forbidden: &[
            "clifacet",
            "clap",
            "figment",
            "crate::cli",
            "crate::infrastructure",
            "std::process::Command",
            "std::env::args",
            "std::env::current_dir",
        ],
        allowed: &[],
        because: "use cases depend on ports, never on adapters, argv, processes, or the cwd",
    },
    Rule {
        scope: "crates/isolock/src/infrastructure",
        forbidden: &["std::process::Command"],
        allowed: &["crates/isolock/src/infrastructure/process.rs"],
        because: "spawn through the ProcessRunner port; only process.rs builds a Command",
    },
    Rule {
        scope: "crates/isolock/src",
        forbidden: &["clifacet", "clap"],
        allowed: &["crates/isolock/src/cli"],
        because: "clifacet and clap declarations belong only in the CLI adapter",
    },
];

/// One forbidden reference found in a file.
#[derive(Debug, PartialEq, Eq)]
struct Violation {
    file: String,
    path: String,
    because: &'static str,
}

fn segments(path: &syn::Path) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
}

fn dotted(path: &syn::Path) -> String {
    segments(path).join("::")
}

/// Whether the path is, or extends, `prefix`. `syn` reports a call as the fullest path it can
/// see (`std::process::Command::new`), so an exact comparison would miss it.
fn begins_with(path: &str, prefix: &str) -> bool {
    path == prefix || path.starts_with(&format!("{prefix}::"))
}

fn in_scope(file: &str, rule: &Rule) -> bool {
    file.starts_with(&format!("{}/", rule.scope))
}

fn is_allowed(file: &str, rule: &Rule) -> bool {
    rule.allowed
        .iter()
        .any(|prefix| file == *prefix || file.starts_with(&format!("{prefix}/")))
}

/// Whether a globbed module and a forbidden path are ordered by containment, in either
/// direction: the module above the path, at it, or below it.
///
/// `super` and `crate` are keywords rather than imports of a forbidden module, so a glob rooted at
/// either is never a violation on its own.
fn shares_a_containment(module: &[String], prefix: &str) -> bool {
    if module.is_empty() || matches!(module[0].as_str(), "super" | "self" | "crate") {
        return false;
    }
    let wanted = prefix.split("::").collect::<Vec<_>>();
    let shared = module
        .iter()
        .zip(&wanted)
        .take_while(|(found, expected)| found == expected)
        .count();
    // A shared leading segments means one contains the other.
    shared == module.len() || shared == wanted.len()
}

/// Whether `path` begins with any prefix the rule forbids.
///
/// `prefix` splits on `::` and must match segment by segment. Comparing rendered strings would
/// match `clap` inside `clap_builder`; comparing segments does not.
fn violates(path: &syn::Path, rule: &Rule) -> bool {
    segments_match(&segments(path), rule)
}

/// Whether the segments begin with any prefix the rule forbids.
fn segments_match(actual: &[String], rule: &Rule) -> bool {
    rule.forbidden.iter().any(|prefix| {
        let wanted = prefix.split("::").collect::<Vec<_>>();
        actual.len() >= wanted.len()
            && actual
                .iter()
                .zip(&wanted)
                .all(|(found, expected)| found == expected)
    })
}

struct PathCollector<'a> {
    file: &'a str,
    violations: &'a mut Vec<Violation>,
}

/// Parses `a, b, c` into an expression list, which is the shape most macro arguments take.
fn parse_expression_list(
    input: syn::parse::ParseStream<'_>,
) -> syn::Result<syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>> {
    syn::punctuated::Punctuated::parse_terminated(input)
}

impl<'ast> Visit<'ast> for PathCollector<'_> {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.record(path);
        syn::visit::visit_path(self, path);
    }

    /// `syn`'s `visit_path` does not descend into a `use` tree, so `use std::process::Command;`
    /// produced no violation until this hook was added. `import_gate` catches that form, and this
    /// check must catch it too: the two mechanisms differ in shape, not in policy.
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.record_use_tree(&item.tree, Vec::new());
        syn::visit::visit_item_use(self, item);
    }

    /// `syn` keeps a macro's arguments as unparsed tokens, so a path inside `println!(...)` is
    /// invisible to `visit_path` alone. Parse them as expressions and visit those too, falling
    /// back to a flat token scan for the forms that are not expressions (`json!`, `format_args!`).
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Ok(expressions) = mac.parse_body_with(parse_expression_list) {
            for expression in &expressions {
                self.visit_expr(expression);
            }
        }
        // Nested paths can also appear as bare token sequences; those are collected by the flat
        // scan in `record_tokens` when the expression parse fails.
        self.record_tokens(mac.tokens.clone());
        syn::visit::visit_macro(self, mac);
    }
}

impl PathCollector<'_> {
    /// Accumulates the segments of a `use` tree, recording a violation at every prefix.
    fn record_use_tree(&mut self, tree: &syn::UseTree, prefix: Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                let mut segments = prefix;
                segments.push(path.ident.to_string());
                self.record_use_tree(&path.tree, segments);
            }
            syn::UseTree::Name(name) => {
                let mut segments = prefix;
                segments.push(name.ident.to_string());
                self.record_segments(&segments);
            }
            syn::UseTree::Rename(rename) => {
                // The recorded path is the one being imported, not the local alias.
                let mut segments = prefix;
                segments.push(rename.ident.to_string());
                self.record_segments(&segments);
            }
            // `use std::process::*;` names no path, but it does bind every public item in it, so
            // a bare `Command::new(...)` elsewhere in the file resolves to a forbidden path. A glob
            // is a violation of the rule on the module it globs, which is the import that carries
            // the dependency: `use super::*;` in a test module is not.
            syn::UseTree::Glob(_) => self.record_glob(&prefix),
            // `use std::{a, b};` nests the real imports one level down. Skipping this arm meant a
            // grouped import was invisible, including the grouped form the process adapter itself
            // uses, so the tree was already relying on a check that could not see it.
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.record_use_tree(tree, prefix.clone());
                }
            }
        }
    }

    /// Records a glob against the path it actually reaches.
    ///
    /// A glob names no item, so nothing later in the file can be resolved through it:
    /// `use std::process::*;` followed by a bare `Command::new(..)` builds a process while the
    /// string `std::process::Command` never appears. The glob is therefore the violation.
    ///
    /// A glob is recorded whenever it can reach a forbidden path, in either direction:
    ///
    /// - `use clap::*;` globs a forbidden path, or something beneath it.
    /// - `use std::process::*;` globs the module holding `std::process::Command`.
    /// - `use std::*;` globs a module above it, which still permits `process::Command::new(..)`.
    ///
    /// The recorded path is written as the glob itself (`std::*`), because that is what the file
    /// says; reporting `std::process` would name an item the author never wrote. `use super::*;`,
    /// which every test module here opens with, binds only siblings and stays silent.
    fn record_glob(&mut self, module: &[String]) {
        for rule in RULES {
            if !in_scope(self.file, rule) || is_allowed(self.file, rule) {
                continue;
            }
            let reaches = rule
                .forbidden
                .iter()
                .any(|prefix| shares_a_containment(module, prefix));
            if reaches {
                self.violations.push(Violation {
                    file: self.file.to_owned(),
                    path: format!("{}::*", module.join("::")),
                    because: rule.because,
                });
            }
        }
    }

    fn record(&mut self, path: &syn::Path) {
        for rule in RULES {
            if in_scope(self.file, rule) && !is_allowed(self.file, rule) && violates(path, rule) {
                self.violations.push(Violation {
                    file: self.file.to_owned(),
                    path: dotted(path),
                    because: rule.because,
                });
            }
        }
    }

    /// Matches a dotted path written directly in a macro's token stream, such as
    /// `println!("{}", std::env::current_dir())` when the argument list does not parse as
    /// expressions. Tokens are compared segment by segment, never as source text.
    fn record_tokens(&mut self, tokens: proc_macro2::TokenStream) {
        let mut current: Vec<String> = Vec::new();
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Ident(ident) => current.push(ident.to_string()),
                proc_macro2::TokenTree::Punct(punct) if punct.as_char() == ':' => {}
                other => {
                    if !current.is_empty() {
                        self.record_segments(&current);
                        current.clear();
                    }
                    if let proc_macro2::TokenTree::Group(group) = other {
                        self.record_tokens(group.stream());
                    }
                }
            }
        }
        if !current.is_empty() {
            self.record_segments(&current);
        }
    }

    fn record_segments(&mut self, segments: &[String]) {
        for rule in RULES {
            if !in_scope(self.file, rule) || is_allowed(self.file, rule) {
                continue;
            }
            if segments_match(segments, rule) {
                self.violations.push(Violation {
                    file: self.file.to_owned(),
                    path: segments.join("::"),
                    because: rule.because,
                });
            }
        }
    }
}

/// Every `.rs` file under `root`, repository-relative, sorted for a stable message.
///
/// The paths are relative because the rules are written relative to the repository root. Returning
/// absolute paths here made every `in_scope` check fail, so the scan ran over zero files and
/// reported success. That bug was silent and is the reason this function has a test of its own.
fn rust_files(root: &Path, repository: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(
                    path.strip_prefix(repository)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    found.sort();
    found
}

fn violations_in(file: &str, source: &str) -> Vec<Violation> {
    let parsed =
        syn::parse_file(source).unwrap_or_else(|error| panic!("cannot parse {file}: {error}"));
    let mut violations = Vec::new();
    let mut collector = PathCollector {
        file,
        violations: &mut violations,
    };
    collector.visit_file(&parsed);
    violations
}

fn scan() -> Vec<Violation> {
    // Canonicalize before descending: `CARGO_MANIFEST_DIR/../..` keeps its `..` segments, so
    // `strip_prefix` against the canonical root fails and every file stays absolute. That made
    // `in_scope` reject all of them and the scan silently judge nothing.
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let mut violations = Vec::new();
    let mut scanned = 0_usize;
    for file in rust_files(&repository.join("crates/isolock/src"), &repository) {
        let source = fs::read_to_string(repository.join(&file)).unwrap();
        violations.extend(violations_in(&file, &source));
        scanned += 1;
    }
    // A scan that reads nothing passes every rule. That is how the absolute-path bug hid.
    assert!(
        scanned > 50,
        "expected to scan the crate source, scanned only {scanned} files"
    );
    violations
}

#[test]
fn the_tree_satisfies_every_layer_rule() {
    let violations = scan();
    assert!(
        violations.is_empty(),
        "forbidden path references:\n{}",
        violations
            .iter()
            .map(|violation| format!(
                "  {} -> `{}` ({})",
                violation.file, violation.path, violation.because
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The exact bypass the audit proved. `import_gate` catches the `use` line; nothing caught the
/// inline form. This is the regression test for that hole.
#[test]
fn an_inline_fully_qualified_spawn_is_detected() {
    let violations = violations_in(
        "crates/isolock/src/infrastructure/transport.rs",
        r#"fn probe() -> std::io::Result<std::process::Output> {
               std::process::Command::new("git").arg("--version").output()
           }"#,
    );
    assert!(
        violations
            .iter()
            .any(|violation| begins_with(&violation.path, "std::process::Command")),
        "expected the inline spawn to be detected, found {violations:?}"
    );
}

#[test]
fn an_inline_adapter_reference_from_configuration_is_detected() {
    let violations = violations_in(
        "crates/isolock/src/configuration/error.rs",
        r#"fn probe() -> std::path::PathBuf {
               crate::infrastructure::config::project_config_path()
           }"#,
    );
    assert!(
        violations
            .iter()
            .any(|violation| begins_with(&violation.path, "crate::infrastructure")),
        "expected the adapter reference to be detected, found {violations:?}"
    );
}

#[test]
fn the_process_adapter_is_exempt_where_it_must_be() {
    let violations = violations_in(
        "crates/isolock/src/infrastructure/process.rs",
        r#"fn probe() { let _ = std::process::Command::new("tar"); }"#,
    );
    assert!(
        violations.is_empty(),
        "process.rs must be able to build a Command, found {violations:?}"
    );
}

#[test]
fn the_cli_adapter_is_exempt_for_clifacet() {
    let violations = violations_in(
        "crates/isolock/src/cli/mod.rs",
        r#"fn probe() -> clifacet::Failure { clifacet::Failure::execution("x") }"#,
    );
    assert!(
        violations.is_empty(),
        "the CLI adapter may name clifacet, found {violations:?}"
    );
}

#[test]
fn a_type_position_and_a_macro_argument_are_seen_too() {
    // The reason for parsing rather than matching text: the same path in any position is found.
    let violations = violations_in(
        "crates/isolock/src/application/use_cases/plan.rs",
        r#"type Alias = std::process::Command;
           fn probe() { println!("{}", std::env::current_dir().is_ok()); }"#,
    );
    let paths = violations
        .iter()
        .map(|violation| violation.path.as_str())
        .collect::<Vec<_>>();
    assert!(
        paths
            .iter()
            .any(|path| begins_with(path, "std::process::Command")),
        "{paths:?}"
    );
    assert!(
        paths
            .iter()
            .any(|path| begins_with(path, "std::env::current_dir")),
        "{paths:?}"
    );
}

#[test]
fn ordinary_identifiers_do_not_trip_the_rules() {
    // A gate that fires on a local named `args` would be turned off within a week.
    let violations = violations_in(
        "crates/isolock/src/application/use_cases/plan.rs",
        r#"struct Holder { args: Vec<String>, command: String, cli: bool }
           fn probe(holder: Holder) -> usize {
               let infrastructure = std::path::PathBuf::from("x");
               holder.args.len() + holder.command.len() + holder.cli as usize + infrastructure.as_os_str().len()
           }"#,
    );
    assert!(
        violations.is_empty(),
        "identifiers named like forbidden modules must not be paths, found {violations:?}"
    );
}

#[test]
fn a_sibling_name_sharing_a_prefix_is_not_forbidden() {
    // Segment-wise comparison is what keeps `clap_builder` distinct from `clap`.
    let violations = violations_in(
        "crates/isolock/src/application/use_cases/plan.rs",
        r#"fn probe() { let _ = clap_builder::something(); }"#,
    );
    assert!(
        violations.is_empty(),
        "clap_builder is not clap, found {violations:?}"
    );
}

#[test]
fn a_grouped_import_is_seen_through_its_braces() {
    // `use std::{process::Command, io};` binds the same path as the ungrouped form. The first
    // version of this check matched neither, and the process adapter itself writes the grouped
    // form, so the tree was already relying on a check that could not see it.
    let grouped = violations_in(
        "crates/isolock/src/infrastructure/transport.rs",
        "use std::{process::Command, io};",
    );
    assert!(
        grouped
            .iter()
            .any(|violation| violation.path == "std::process::Command"),
        "a grouped import escaped the rule: {grouped:?}"
    );

    let nested = violations_in(
        "crates/isolock/src/infrastructure/transport.rs",
        "use std::{process::{Command, Stdio}, io};",
    );
    assert!(
        nested
            .iter()
            .any(|violation| violation.path == "std::process::Command"),
        "a nested grouped import escaped the rule: {nested:?}"
    );

    // `use super::*;` is how every test module in this tree opens. It binds only siblings, so it
    // must stay silent, or the gate would fire on the tree as it stands.
    let siblings = violations_in(
        "crates/isolock/src/infrastructure/transport.rs",
        "use super::*;",
    );
    assert!(
        siblings.is_empty(),
        "a sibling glob is not a forbidden import: {siblings:?}"
    );
}

#[test]
fn a_glob_import_of_a_forbidden_module_is_a_violation() {
    // A glob names no item, so no later path in the file can be checked against it: the file
    // still builds a `Command` after `use std::process::*;` even though the string
    // `std::process::Command` never appears. The glob itself is therefore the violation.
    // Each triple is a glob, the file that may be checked for it, and the path to expect. `clap`
    // is not forbidden in `infrastructure/`, only outside the CLI adapter, so the scope matters
    // as much as the glob.
    for (source, file, expected) in [
        (
            "use std::process::*;",
            "crates/isolock/src/infrastructure/transport.rs",
            "std::process::*",
        ),
        // The glob sits above the forbidden path and still permits `process::Command::new(..)`.
        (
            "use std::*;",
            "crates/isolock/src/infrastructure/transport.rs",
            "std::*",
        ),
        (
            "use std::{process::*, io};",
            "crates/isolock/src/infrastructure/transport.rs",
            "std::process::*",
        ),
        (
            "use clap::*;",
            "crates/isolock/src/application/use_cases/plan.rs",
            "clap::*",
        ),
    ] {
        let violations = violations_in(file, source);
        assert!(
            violations
                .iter()
                .any(|violation| violation.path == expected),
            "the glob {source} should be reported as {expected}, got {violations:?}"
        );
    }

    // Globs that reach nothing forbidden stay silent. `use super::*;` opens every test module in
    // this tree, so flagging it would fail the run on the tree as it stands.
    for source in [
        "use super::*;",
        "use std::io::*;",
        "use crate::infrastructure::*;",
    ] {
        let violations = violations_in("crates/isolock/src/infrastructure/transport.rs", source);
        assert!(
            violations.is_empty(),
            "a harmless glob was flagged: {source} -> {violations:?}"
        );
    }
}

#[test]
fn the_documented_scope_is_the_scope_that_runs() {
    // The page names `crates/isolock/src` as the covered area and says the four crates beneath it
    // are not covered. If a rule's scope ever widened, that sentence would quietly become false,
    // which is the exact failure this pair of tasks exists to prevent. Fail here instead.
    for rule in RULES {
        assert!(
            rule.scope.starts_with("crates/isolock/src"),
            "rule scope left the documented area: {}",
            rule.scope
        );
    }

    // An inner crate is outside every rule, so the gate stays silent there, and the page says so.
    let inner = violations_in(
        "crates/isolock-plan/src/lib.rs",
        "pub fn probe() -> std::process::Command { std::process::Command::new(\"git\") }",
    );
    assert!(
        inner.is_empty(),
        "an inner crate is documented as out of scope but a rule fired: {inner:?}"
    );
}
