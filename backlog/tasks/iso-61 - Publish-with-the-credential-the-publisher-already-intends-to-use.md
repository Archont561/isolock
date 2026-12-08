---
id: ISO-61
title: Publish with the credential the publisher already intends to use
status: Done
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

**Measured 2026-12-08, and the hypothesis above was wrong.** The first guess was that Git
does not carry `http.<url>.extraheader` through `include.path`. It does: built by hand, the
same private-repository setup reads the header back without complaint. So the include is not
the mechanism at fault, and that explanation must not be reused.

What is measured, by running the publisher's own setup on a runner (`tools airlock
credential-probe`, run 48049970923):

```text
notice  credential probe :: extraheader ABSENT; push exit 128
error   credential probe :: the private GIT_DIR cannot publish;
                          fatal: could not read Username for 'https://github.com'; terminal prompts disabled
```

So on a runner the header is **absent through the private `GIT_DIR`** while the checkout's push
works. The same probe run in the development sandbox also reports ABSENT but pushes successfully
with exit 0 — the sandbox's GitHub traffic is proxy-authenticated out of band, which is why this
question cannot be settled there and must be answered on a runner.

**Where it lives is now measured** (run 48053347872, `tools airlock credential-probe`):

```text
notice  credential lost through isolation ::
        http.https://github.com/.extraheader
        (local:file:/home/runner/work/_temp/git-credentials-976ee79d-c1e7-4b58-bc71-b940ddc96bc2.config)
notice  credential present :: <none>
```

The credential is **not** in the checkout's `.git/config`. `actions/checkout` writes it to a
separate temporary file and points Git at that file with `include.path`. The publisher copies
the checkout's config, which names the temporary file and reproduces no credential, while the
file itself never travels. Nothing in this repository references `git-credentials-*`; the file
is the action's.

That establishes **where** the credential is, not **why** the copied include fails to reach it.
Reproductions of the same shape — absolute include, include naming a file beside the
repository, two-level chain — all resolve the credential correctly through a private `GIT_DIR`
here, so the difference is specific to the runner and is still unexplained. A fix was written
and withdrawn: it carried the included files explicitly, but it changed no observable behaviour
in reproduction, and a test written for it passed with the fix removed, so it discriminated
nothing. Guessing on the credential path is worse than leaving the defect open.

**Cause measured 2026-12-08 (run 48058254205), by dumping the private repository's own
configuration at the moment `push` failed** (`git config --list --show-origin --show-scope`
through the failing `GIT_DIR`, not reconstructed afterwards). The checkout's `.git/config`
contains:

```text
includeif.gitdir:/home/runner/work/isolock/isolock/.git.path
includeif.gitdir:/github/workspace/.git.path
```

`actions/checkout` does not name its credential file with a plain `include.path`; it uses
`includeIf.gitdir:<checkout>/.git.path`, so the include applies only when Git's directory is
that checkout. `Publisher::open` builds its private repository in a staging directory, so the
condition is false there and the credential is silently absent — which is why the copied
`include.path` in the private repository pointed at a file whose useful entry never matched.
The hand-built reproduction missed it because it reproduced a plain include; the sandbox
missed it because it authenticates out of band. `Publisher` now re-applies the code
repository's `includeIf.gitdir:` entries as plain includes in the private repository, dropping
a condition that cannot hold there and whose purpose is credential delivery.

The action writes several such conditions naming one file, so duplicates are dropped: carrying
the file twice duplicates `http.<url>.extraheader`, and a remote rejects the duplicate
Authorization header with 400 instead of honouring it. The first version of this fix failed
that way on run 48060584854, and a test now names one file three times.

Either resolution must stay inside `Publisher`. No new secret, no credential held outside the
existing repository configuration, and no widening of what the publisher can reach.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria

<!-- BEGIN AC -->
- [x] #1 The unproven hypothesis is settled rather than assumed: the task records whether the
  checkout's credential is reachable through the private repository's `include.path`, with the
  command and its output that shows it, before a fix is chosen.
- [x] #2 `push` to an HTTPS remote that requires a credential authenticates using the
  repository's own credential configuration, with no new secret and no artifact outside it.
- [x] #3 The isolation the private repository exists for is unchanged: objects, refs,
  `FETCH_HEAD`, shallow state, and the index still come from the staging directory, and a test
  asserts that the code repository's refs and objects are not written.
- [x] #4 `GIT_TERMINAL_PROMPT=0` is retained, so a missing credential fails immediately and
  names the cause instead of waiting on a prompt that cannot be answered.
- [x] #5 A failure still reports Git's own stderr, not only the generic clause, so the next
  authentication defect is diagnosable from an annotation.
- [x] #6 The workflow publishes a generation to `isolock/v1`: a dispatched run acquires the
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
- 2026-12-08: AC#1 measured. `tools airlock credential-probe` reproduces the publisher's
  private bare repository and `include.path` setup, reports whether the header is reachable,
  and attempts a push so the answer is observed rather than inferred. On a runner the header
  is ABSENT and the push exits 128 with "could not read Username"; in the sandbox the header
  is also ABSENT yet the push succeeds, proving the sandbox authenticates out of band and
  cannot model this. The probe is diagnostic and was removed after use; the workflow it ran
  from is not on `main`.
- The include mechanism itself was cleared, not assumed: a hand-built reproduction reads
  `http.<url>.extraheader` back through `include.path` normally, so the original hypothesis
  ("Git does not carry that key through an include") is disproved and is not the cause.
- 2026-12-08: AC#1 additionally measured the credential's origin on a runner (run 48053347872):
  it sits in the checkout action's own temporary config file, named by `include.path` from the
  checkout's `.git/config`, and is absent through the publisher's private `GIT_DIR`. A
  speculative fix and its test were written and withdrawn — the test passed with the fix
  removed, so it proved nothing. What remains is to observe the private repository's config
  from inside a real failing publish.
- 2026-12-08: **fixed and verified on a runner.** Run 48063532373 acquired the reviewed cargo
  selection and published it: `refs/heads/isolock/v1` exists for the first time, at
  `d8c41022f33f`, holding 417 `ingestion/records/`, 417 `cas/sha256/` objects and the storage
  manifest. The step then failed at the profile publication, as predicted; that is a separate
  cause and is recorded below.
- #3 is held by an existing BDD scenario ("the producer checkout and project configuration
  remain unchanged"), which diffs `HEAD`, the index, `isolock.toml`, `.git/config`,
  `FETCH_HEAD`, `shallow` and every ref across a publish. Carrying a credential into the
  private repository did not touch it.
- #4 and #5 were both exercised by this defect rather than merely retained: the missing
  credential failed instantly with "could not read Username" instead of prompting, and the
  annotation carrying Git's stderr is what showed the `includeif.gitdir:` lines. #5 needed one
  more silence closed: a failed `ls-remote` reported only "a failed lookup is not an empty
  branch", which hid the duplicate-header 400, so it now reports Git's reason too.
- The diagnostic that found this was temporary and is gone: the config dump was gated behind
  `ISOLOCK_DEBUG_PUBLICATION` and removed from the workflow before merge. It is worth
  remembering that the annotation had to keep ~40 stderr lines — a fixed three-line tail
  truncated the dump to two entries.
- **Separated, not fixed here:** the profile publication fails with "no locked profile plan".
  `.isolock/plans/` is un-ignored by `.gitignore` but has no tracked file, so the plan was
  never locked in-repo. `isolock plan --profile rust-pixi --platform linux-64` locks it here
  (474 artifacts: the manifest's 472-entry closure plus the `isolock` and `pixi` seeds), and
  the plan pins the storage commit it was planned against, so it has to be re-locked after the
  last payload publication. Committing a plan is a decision, not a chore: it expires whenever
  the closure changes. It is tracked as its own item.
