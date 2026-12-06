//! Keep the Cargo crate graph pointing the way the architecture says it does.
//!
//! The five `import_gate` rules in `.alint.yml` police imports *inside* `crates/isolock`.
//! Nothing in them, and nothing in Cargo, stops `isolock-plan` from depending on
//! `isolock-proxy`. That edge would invert the layering while every existing rule still passed,
//! so the crate graph needs its own gate. `file_graph`'s `forbidden_edges` cannot do it: it
//! resolves path-shaped references, and a Cargo dependency names a package, not a path.
//!
//! The graph is declared once, lowest crate first, and every assertion is derived from it.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid policy fixtures must fail the test.

use rstest::fixture;
use rstest_bdd_macros::{given, scenario, then, when};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The layering, declared once. A crate may depend only on crates named here, and only on ones
/// that appear *before* it. `isolock` is the binary and the composition root, so it sits on top.
const LAYERS: [&str; 5] = [
    "isolock-core",
    "isolock-cas",
    "isolock-plan",
    "isolock-proxy",
    "isolock",
];

/// Allowed edges, keyed by dependent. Recording direction is the point: `plan -> proxy` is
/// absent, and its absence is what the gate protects.
fn allowed_edges() -> BTreeMap<&'static str, Vec<&'static str>> {
    BTreeMap::from([
        ("isolock-core", vec![]),
        ("isolock-cas", vec!["isolock-core"]),
        ("isolock-plan", vec!["isolock-core", "isolock-cas"]),
        (
            "isolock-proxy",
            vec!["isolock-core", "isolock-cas", "isolock-plan"],
        ),
        (
            "isolock",
            vec![
                "isolock-core",
                "isolock-cas",
                "isolock-plan",
                "isolock-proxy",
            ],
        ),
    ])
}

fn workspace_members() -> Vec<String> {
    let manifest: toml::Value = toml::from_str(include_str!("../../../Cargo.toml")).unwrap();
    manifest["workspace"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| {
            PathBuf::from(member.as_str().unwrap())
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// Crate names declared under `[dependencies]`, `[dev-dependencies]`, and
/// `[build-dependencies]`, plus any target-specific sections. Only workspace crates matter, so
/// third-party names are filtered by the caller.
fn declared_dependencies(manifest: &toml::Value) -> Vec<String> {
    let mut found = Vec::new();
    let sections = ["dependencies", "dev-dependencies", "build-dependencies"];
    for section in sections {
        if let Some(table) = manifest.get(section).and_then(|value| value.as_table()) {
            found.extend(table.keys().cloned());
        }
    }
    if let Some(targets) = manifest.get("target").and_then(|value| value.as_table()) {
        for target in targets.values() {
            for section in sections {
                if let Some(table) = target.get(section).and_then(|value| value.as_table()) {
                    found.extend(table.keys().cloned());
                }
            }
        }
    }
    found
}

/// The forbidden edges in the graph, as `(dependent, dependency)` pairs. Empty means compliant.
///
/// This is the whole policy in one function, so the BDD assertions and the regression tests read
/// the same rule instead of restating it.
fn forbidden_edges(
    layers: &[&str],
    manifests: &BTreeMap<String, Vec<String>>,
) -> Vec<(String, String)> {
    let mut violations = Vec::new();
    for (position, dependent) in layers.iter().enumerate() {
        let Some(dependencies) = manifests.get(*dependent) else {
            continue;
        };
        for dependency in dependencies {
            // A crate in the graph may only depend on crates ranked strictly below it.
            let allowed = layers
                .iter()
                .position(|candidate| candidate == dependency)
                .is_some_and(|rank| rank < position);
            if !allowed {
                violations.push(((*dependent).to_owned(), dependency.clone()));
            }
        }
    }
    violations
}

struct CrateGraphWorld {
    layers: Vec<String>,
    manifests: RefCell<BTreeMap<String, Vec<String>>>,
    violations: RefCell<Vec<(String, String)>>,
}

#[fixture]
fn world() -> CrateGraphWorld {
    CrateGraphWorld {
        layers: LAYERS.iter().map(|name| (*name).to_owned()).collect(),
        manifests: RefCell::new(BTreeMap::new()),
        violations: RefCell::new(Vec::new()),
    }
}

#[given("the declared Rust workspace crates")]
fn declared_workspace(world: &CrateGraphWorld) {
    let members = workspace_members();
    let mut declared = members.clone();
    declared.sort();
    let mut expected = world.layers.clone();
    expected.sort();
    assert_eq!(
        declared, expected,
        "the declared layering and the Cargo workspace members disagree; adding a crate means \
         placing it in the graph"
    );
    let mut allowed = allowed_edges();
    for layer in &world.layers {
        assert!(
            allowed.contains_key(layer.as_str()),
            "{layer} has no recorded allowed edges"
        );
    }
    // The recorded table and the layer order must agree, or the two drift apart silently.
    for (dependent, dependencies) in &mut allowed {
        dependencies.sort_unstable();
        let mut from_order: Vec<&str> = world
            .layers
            .iter()
            .take_while(|layer| *layer != dependent)
            .map(String::as_str)
            .collect();
        from_order.sort_unstable();
        assert_eq!(
            dependencies.as_slice(),
            from_order.as_slice(),
            "{dependent} has allowed edges that contradict the declared order"
        );
    }
}

#[when("every crate manifest's isolock dependencies are read")]
fn read_manifests(world: &CrateGraphWorld) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let members = workspace_members();
    let mut manifests = BTreeMap::new();
    for member in &members {
        let path = root.join("crates").join(member).join("Cargo.toml");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let manifest: toml::Value = toml::from_str(&raw)
            .unwrap_or_else(|error| panic!("cannot parse {}: {error}", path.display()));
        let own = manifest["package"]["name"]
            .as_str()
            .expect("every workspace member declares a package name");
        assert_eq!(own, member, "directory name and package name disagree");
        let dependencies = declared_dependencies(&manifest)
            .into_iter()
            .filter(|name| members.contains(name))
            .collect();
        manifests.insert(member.clone(), dependencies);
    }
    assert_eq!(manifests.len(), members.len());
    *world.violations.borrow_mut() = forbidden_edges(
        &world.layers.iter().map(String::as_str).collect::<Vec<_>>(),
        &manifests,
    );
    *world.manifests.borrow_mut() = manifests;
}

#[then("each crate depends only on the crates allowed beneath it")]
fn only_lower_crates(world: &CrateGraphWorld) {
    let violations = world.violations.borrow();
    assert!(
        violations.is_empty(),
        "forbidden crate dependencies: {}",
        violations
            .iter()
            .map(|(dependent, dependency)| format!("{dependent} -> {dependency}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

#[then("the recorded layering direction holds for every edge")]
fn recorded_direction(world: &CrateGraphWorld) {
    // Every edge that does exist must appear in the declared table, so the table is a complete
    // record of the graph and not a partial one that happens to agree.
    let allowed = allowed_edges();
    let mut seen = 0;
    for (dependent, dependencies) in world.manifests.borrow().iter() {
        for dependency in dependencies {
            assert!(
                allowed
                    .get(dependent.as_str())
                    .is_some_and(|edges| edges.contains(&dependency.as_str())),
                "undeclared edge {dependent} -> {dependency}"
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "the crate graph has no edges at all");
}

#[scenario(
    path = "../../backlog/features/workspace-crate-graph.feature",
    index = 0
)]
fn bdd_workspace_crate_graph(world: CrateGraphWorld) {
    let _ = world;
}

#[test]
fn the_current_graph_is_compliant() {
    let world = world();
    declared_workspace(&world);
    read_manifests(&world);
    only_lower_crates(&world);
    recorded_direction(&world);
}

#[test]
fn an_inverted_edge_names_both_crates() {
    // The exact sabotage the task asks for: `isolock-plan` depending on the proxy.
    let manifests = BTreeMap::from([
        ("isolock-core".to_owned(), vec![]),
        ("isolock-cas".to_owned(), vec!["isolock-core".to_owned()]),
        ("isolock-plan".to_owned(), vec!["isolock-proxy".to_owned()]),
        ("isolock-proxy".to_owned(), vec![]),
        ("isolock".to_owned(), vec![]),
    ]);
    let violations = forbidden_edges(&LAYERS, &manifests);
    assert_eq!(
        violations,
        [("isolock-plan".to_owned(), "isolock-proxy".to_owned())]
    );
    let rendered = format!("{} -> {}", violations[0].0, violations[0].1);
    assert!(rendered.contains("isolock-plan") && rendered.contains("isolock-proxy"));
}

#[test]
fn depending_on_a_higher_crate_in_any_slot_is_forbidden() {
    for (dependent, dependency) in [
        ("isolock-core", "isolock-cas"),
        ("isolock-cas", "isolock-plan"),
        ("isolock-cas", "isolock-proxy"),
        ("isolock-plan", "isolock-proxy"),
        ("isolock-proxy", "isolock"),
    ] {
        let manifests = BTreeMap::from([(dependent.to_owned(), vec![dependency.to_owned()])]);
        assert_eq!(
            forbidden_edges(&LAYERS, &manifests),
            [(dependent.to_owned(), dependency.to_owned())],
            "{dependent} -> {dependency} must be rejected"
        );
    }
}

#[test]
fn depending_on_the_same_or_a_lower_crate_is_allowed() {
    for (dependent, dependency) in [
        ("isolock-cas", "isolock-core"),
        ("isolock-plan", "isolock-cas"),
        ("isolock-plan", "isolock-core"),
        ("isolock-proxy", "isolock-plan"),
        ("isolock", "isolock-proxy"),
    ] {
        let manifests = BTreeMap::from([(dependent.to_owned(), vec![dependency.to_owned()])]);
        assert!(
            forbidden_edges(&LAYERS, &manifests).is_empty(),
            "{dependent} -> {dependency} must be allowed"
        );
    }
}

#[test]
fn a_crate_depending_on_itself_is_forbidden() {
    let manifests = BTreeMap::from([("isolock-plan".to_owned(), vec!["isolock-plan".to_owned()])]);
    assert_eq!(
        forbidden_edges(&LAYERS, &manifests),
        [("isolock-plan".to_owned(), "isolock-plan".to_owned())]
    );
}

#[test]
fn dev_and_build_dependencies_are_policed_too() {
    // A dev-dependency on a higher crate inverts layering just as effectively as a normal one,
    // and it is the easier mistake to make while writing a test.
    let manifest: toml::Value = toml::from_str(
        r#"
[package]
name = "isolock-plan"

[dependencies]
isolock-core = "1"

[dev-dependencies]
isolock-proxy = "1"

[build-dependencies]
isolock-cas = "1"

[target.'cfg(unix)'.dependencies]
isolock = "1"
"#,
    )
    .unwrap();
    let mut found = declared_dependencies(&manifest);
    found.sort();
    assert_eq!(
        found,
        ["isolock", "isolock-cas", "isolock-core", "isolock-proxy"]
    );
}

#[test]
fn every_layer_is_recorded_in_the_allowed_table() {
    let allowed = allowed_edges();
    let mut recorded: Vec<&str> = allowed.keys().copied().collect();
    recorded.sort_unstable();
    let mut layers = LAYERS.to_vec();
    layers.sort_unstable();
    assert_eq!(recorded, layers);
}

#[test]
fn the_layers_are_declared_lowest_first() {
    // The gate reads position as rank, so the order is load-bearing rather than cosmetic.
    let no_duplicates: std::collections::BTreeSet<&str> = LAYERS.into_iter().collect();
    assert_eq!(
        no_duplicates.len(),
        LAYERS.len(),
        "a layer is declared twice"
    );
    assert_eq!(LAYERS[0], "isolock-core", "the lowest crate must be first");
    assert_eq!(
        *LAYERS.last().unwrap(),
        "isolock",
        "the binary must be last"
    );
    let rank = |name: &str| LAYERS.iter().position(|layer| *layer == name).unwrap();
    assert!(rank("isolock-plan") < rank("isolock-proxy"));
    assert!(rank("isolock-core") < rank("isolock-cas"));
}
