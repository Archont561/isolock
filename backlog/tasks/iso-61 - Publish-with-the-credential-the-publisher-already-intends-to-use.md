---
id: ISO-61
title: Publish with the credential the publisher already intends to use
status: To Do
assignee: []
created_date: '2026-12-08 00:00'
labels: []
milestone: m-13
dependencies: [ISO-59]
type: task
ordinal: 61000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`isolock push` cannot authenticate to an HTTPS remote, so the ingestion workflow has never
published a generation. `refs/heads/isolock/v1` does not exist, and the first three dispatched
runs of `.github/workflows/isolock.yml` all failed at publication.

Measured on dispatched run `48022770468` (2026-12-08), after ISO-59 made
acquisition succeed and the push became the first failure:

```text
isolock push failed :: exit 1: ...
  Git non-force publication (remote may have advanced; retry from its new tip) failed;
  check repository access, author configuration, and storage history:
  fatal: could not read Username for 'https://github.com': terminal prompts disabled
```

`ingest` in the same run acquired and verified all 417 reviewed crates, so acquisition is not
implicated: the bytes are present and the digest checks pass. Publication alone fails.

**This contradicts the publisher's own stated design.** `Publisher::open` creates a private
bare repository and then copies the code repository's configuration into it:

```rust
// Preserve repository-local author, credential and hook configuration, but
// isolate objects, refs, FETCH_HEAD and shallow state as well as the index.
```

followed by `git config --file <staging>/git/config --add include.path <common-dir>/config`.

The isolation intent — private objects, refs, and index — is sound and is exercised by tests.
The credential half of that sentence is simply not true at this moment, and nothing failed
loudly to say so: `GIT_TERMINAL_PROMPT=0` turns the missing credential into an instant error,
which is correct behaviour and is how the defect became visible at all.

Unproven, and the first thing this task must settle: **why** the include does not carry the
credential. `actions/checkout` persists its token as `http.https://github.com/.extraheader` in
the checkout's `.git/config`. Git does not treat that key as included by `include.path`, so
the include plausibly reproduces every other setting and silently omits the only one that
matters. That is a hypothesis, not a measurement, and the fix depends on which case is true:

- If the token is absent from the included config, the include is the defect.
- If the token is present, something else drops it, and an explicit credential path is
  needed regardless.

Either resolution must stay inside `Publisher`. No new secret, no credential held outside the
existing repository configuration, and no widening of what the publisher can reach.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [ ] #1 The unproven hypothesis is settled rather than assumed: the task records whether the
  checkout's credential is reachable through the private repository's `include.path`, with the
  command and its output that shows it, before a fix is chosen.
- [ ] #2 `push` to an HTTPS remote that requires a credential authenticates using the
  repository's own credential configuration, with no new secret and no artifact outside it.
- [ ] #3 The isolation the private repository exists for is unchanged: objects, refs,
  `FETCH_HEAD`, shallow state, and the index still come from the staging directory, and a test
  asserts that the code repository's refs and objects are not written.
- [ ] #4 `GIT_TERMINAL_PROMPT=0` is retained, so a missing credential fails immediately and
  names the cause instead of waiting on a prompt that cannot be answered.
- [ ] #5 A failure still reports Git's own stderr, not only the generic clause, so the next
  authentication defect is diagnosable from an annotation.
- [ ] #6 The workflow publishes a generation to `isolock/v1`: a dispatched run acquires the
  reviewed selection and `push` reports the commit it published.
<!-- END AC -->

## Notes

- Blocked the first publish attempt on 2026-12-08. Every dispatched run before this failed;
  `isolock/v1` has never existed, so the first successful publish will be an orphan generation.
- #5 is supplied by pull request #74 ("Make airlock failures readable without the job log"),
  which merges first. The annotation it adds is what reported the
  `could not read Username` line: before it, the run said only "Process completed with exit
  code 1" and the cause was not visible from the checks API.
- Distinguish this from a remote that is genuinely unreachable or a token lacking
  `contents: write`. The job declares `permissions: contents: write`, and the failure is
  "could not read Username", which is the local configuration not providing a credential —
  not the server rejecting one.
- Publication is not the only step that will fail next. `profile` publication also needs a
  locked plan, and `.isolock/plans/` is permitted by `.gitignore` but carries no tracked file,
  so a first run may fail at the profile step even once payload publication works. Record what
  follows rather than fixing it here.
