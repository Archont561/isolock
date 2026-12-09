---
id: ISO-69
title: Emit machine-readable ingest-pins output
status: To Do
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
- [ ] #1 Redirected output is valid JSON on its own: `isolock ingest-pins ... > pins.json`
  parses, and `isolock ingest --manifest pins.json` accepts it.
- [ ] #2 Every explanatory line moves to stderr, so stdout carries the manifest and nothing
  else, and an error leaves stdout empty rather than truncated.
- [ ] #3 Tests cover the redirect, the omitted-local-only-seed case, and error output, each
  asserting on stdout and stderr separately.
<!-- END AC -->

## Notes

- Found while closing ISO-65. The workaround used there was to strip the first two lines and
  the trailer, which is exactly the hand-editing `ingestion.mdx` argues against.
- The prose is useful to a human, so it belongs on stderr rather than being deleted.
