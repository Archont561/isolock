Feature: The Rust workspace crate graph keeps its layering direction

  Scenario: Every workspace crate depends only on crates below it
    Given the declared Rust workspace crates
    When every crate manifest's isolock dependencies are read
    Then each crate depends only on the crates allowed beneath it
    And the recorded layering direction holds for every edge
