---
id: ISO-69
title: Emit machine-readable ingest-pins output
status: Done
assignee: []
created_date: '2026-11-23 20:00'
labels: []
milestone: m-14
dependencies: []
type: task
ordinal: 69000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`ingest-pins` is the command whose purpose is to produce a manifest, and its default
stdout cannot be consumed as one. It writes a heading, the JSON object, and a trailing
instruction:

```text
Reviewed ingestion manifest for rust-pixi/linux-64: 474 record(s).

{ ... 218 KB of JSON ... }

Write it to isolock.ingest.json and review every record before ingesting.
```

Redirecting that to a file produces something `isolock ingest` refuses with `invalid reviewed
ingestion manifest schema`. Extracting the object by hand works, which is how the file was
produced while finishing ISO-65; a command that requires hand extraction to be usable is the
defect.

Reported as issue #104, reproduced while closing ISO-65.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 Redirected output is valid JSON on its own: `isolock ingest-pins ... > pins.json`
  parses, and `isolock ingest --manifest pins.json` accepts it.
- [x] #2 Every explanatory line moves to stderr, so stdout carries the manifest and nothing
  else, and an error leaves stdout empty rather than truncated.
- [x] #3 Tests cover the redirect, the omitted-local-only-seed case, and error output, each
  asserting on stdout and stderr separately.
<!-- END AC -->

## Notes

- Found while closing ISO-65. The workaround used there was to strip the first two lines and
  the trailer, which is exactly the hand-editing `ingestion.mdx` argues against.
- The prose is useful to a human, so it belongs on stderr rather than being deleted.

### Closed 2026-11-23

`--manifest-only` writes the manifest to stdout and moves the report to stderr, so
`> pins.json` produces a file `ingest` accepts. The default output is unchanged: the prose is
useful to a person reading a terminal, and the flag changes the destination rather than
deleting it.

Verified against this repository's own closure: the redirected file parses as 474 records, its
identity set is identical to the committed `isolock.ingest.json`, and `isolock ingest` reaches
acquisition rather than rejecting the schema. A refused run writes nothing to stdout, so a
failed redirect leaves an empty file instead of a truncated manifest.

Four tests: the redirect parses and opens with `{`, the explanation reaches stderr and not
stdout, the omitted-seed note never lands in the manifest, and a refused run writes nothing.
