# apk2 acceptance examples

[Project website](https://vfi64.github.io/apk2/) · [Downloads](https://github.com/vfi64/apk2/releases/tag/v0.5.0)

This repository contains the first Rust implementation of the local candidate
gate and proposal workflow, plus eleven Python reference examples. Both test
suites use disposable local Git repositories.

## Local candidate gate

Build with `cargo build --release --locked`. The binary needs Git on macOS or
Linux. Run it from the intended worktree or a subdirectory. Supply the expected
root and identity independently of Git discovery. For example:

```sh
apk2 gate --root /path/to/checkout --identity github.com/owner/repo \
  --base FULL_COMMIT_ID --path src/main.rs --path tests/example.rs \
  -- /absolute/path/to/checker
```

Each selection is a literal path relative to the workspace root. The gate reads
the base into a temporary Git index, applies the selected working-tree changes,
and builds a tree object. It copies regular Git blobs and their executable bits
into a separate directory. The checker runs there with temporary `HOME` and
`TMPDIR` and an inherited `PATH`. Use a trusted checker and repository. The
temporary directory and environment are not an operating-system sandbox.

Stdout contains one JSON object with `state`, `base`, `tree`, `policy`, and
`checks`. The manual checker form returns a null `policy` and an empty `checks`
list. Candidate object IDs are present once preparation and the check report
are available. Diagnostics go to stderr, including checker stderr.

| Exit code | State | Meaning |
| --- | --- | --- |
| 0 | PASS | Checker exited 0 on the candidate. |
| 1 | REJECTED | Checker exited 1 on the candidate. |
| 2 | ERROR | Candidate preparation failed or the checker failed to start, was interrupted, or exited with another code. |
| 3 | BLOCKED | Arguments, expected workspace, identity, or base did not satisfy a precondition. |

The gate writes Git objects and leaves refs, the real index, and the original
checkout untouched during normal operation. Git trees containing symlinks or
submodules are outside this first slice and produce an error. The gate has no
commit or remote operation and does not authenticate owner approval.

Run `cargo test --release --locked` to exercise the compiled CLI in fresh
repositories. The CI matrix runs these tests on macOS and Linux.

Download the tagged binary for your platform from the [apk2 release page](https://github.com/vfi64/apk2/releases/tag/v0.5.0). Use the accompanying
[installation guide](https://github.com/vfi64/apk2/releases/download/v0.5.0/INSTALL.md)
and SHA-256 checksums to verify and unpack it. `SOURCE_COMMIT` records the
checkout used to build the binary. The CI also provides short-lived artifacts
from individual runs.

**New in v0.5.0.** `apk2 sync` archives merged proposals, and `apk2 task view`
shows “waits for the owner's next task” when the accepted task note has not
changed. `--by` accepts only the owner login or `agent`; agent assumptions are
marked in the task view.

## Local commit proposal

`apk2 propose` takes the gate arguments and requires three additional options:

- `--source-ref refs/heads/BRANCH` names the local branch expected to point
  directly to the supplied `--base` commit.
- `--proposal NAME` names the destination `refs/apk2/proposals/NAME`. Start
  with an ASCII letter or digit, followed by letters, digits, dots, underscores
  or hyphens. Git's ref-name rules also apply.
- `--message TEXT` supplies the nonempty commit message. Configure Git author
  and committer identity in the repository (for example, the local
  `user.name` and `user.email` settings).

The proposal runs a fresh gate and creates the commit from that tree with the
supplied base as its only parent. Git checks the source ref and creates the
proposal ref in a single transaction. The source branch, user index, and
checkout stay in place. The commit is available for inspection through the
proposal ref. The owner handles any transfer to GitHub.

The result includes the gate fields and adds `commit` and `outcome`. A newly
created proposal returns `PASS` with `DONE`. An existing proposal with the same
tree, parent, and message (ignoring trailing newlines) returns `PASS` with
`NOOP` after a fresh check. A moved source ref, a conflicting proposal, or a
symbolic ref yields `BLOCKED`. When there is no successful proposal, `commit`
and `outcome` are null. A failed ref transaction can leave an unreferenced Git
object behind. A retry rechecks the tree and the state of both refs.

### Include task decisions in the proposal

When the task note configured by the base policy differs from `--base`,
`propose` includes it in the candidate even if `--path` only names code.
It checks the changed note with the same validation as `apk2 task check`
and blocks the proposal if the note is invalid. The report sets
`note_included` to `true` when the proposal includes a changed note.
An unchanged note requires explicit selection to enter the path list.
The protected-path rules apply to the automatically included note.

### Revise an open proposal

Repeat the proposal command with the same `--proposal NAME` and `--base`,
and add `--revise`. The current proposal must descend from that base along
a single-parent chain. A revision checks the new candidate, creates a
commit whose parent is the current proposal, and updates the ref only if
its old value still matches. The same tree and message yield `NOOP`.
Push the same ref again to update the open pull request by fast-forward:

```sh
git push origin refs/apk2/proposals/NAME:refs/heads/apk2/NAME
```

## Sync after the owner merges

From the repository root, run:

```sh
apk2 sync --root "$PWD" --identity github.com/OWNER/REPO
```

With the accepted branch checked out (for example `main` for
`refs/remotes/origin/main`), `sync` fetches just that branch from `origin`.
HEAD must be an ancestor of the fetched commit. Local edits, deletions and
untracked copies must match the fetched state, and staged changes must match
it in the index as well. A mismatch returns `BLOCKED` with the affected paths.
Index entries hidden from normal status checking also block sync. Ignored
files stay in place, and an update that would replace one is blocked.

On `PASS`, `sync` advances the local branch and its tracking ref, updates the
worktree and index, and reports the old and new commit IDs. In the same ref transaction it moves each merged local proposal from
`refs/apk2/proposals/NAME` to `refs/apk2/merged/NAME`, replacing any previous
archive of that name. The JSON lists the source refs under `deleted`, the archive
refs under `archived` and the remaining proposal refs under `unmerged`. The remote operation is a read.

## Committed policy and initialization

Run `apk2 init --root ROOT --identity github.com/OWNER/REPO` from the target
worktree. It creates any missing `.apk2/policy.toml`, `TASK.md`,
`.apk2/AGENT_RULES.md`, `.claude/settings.json` and `.gitignore`.
The generated `.gitignore` covers `__pycache__/`, `*.pyc` and `.DS_Store`.
Existing files are skipped. To adopt the 0.5.0 rules in an existing repository,
submit an owner proposal for `.apk2/AGENT_RULES.md`. Replace the instruction to
edit the next step after sync with the rule to use the owner's login for owner
decisions and `--by agent` for the agent's own assumptions.
Point the agent's `AGENTS.md` or `CLAUDE.md` to `.apk2/AGENT_RULES.md`. The owner
configures at least one check and commits the initial setup. For example:

```toml
schema = 1
identity = "github.com/owner/repo"
note = "TASK.md"
accepted_ref = "refs/remotes/origin/main"
protected = [".apk2/", ".claude/settings.json", ".github/workflows/"]

[checks.unit]
run = ["cargo", "test", "--locked"]

[hook]
deny = [["git", "commit"], ["git", "push"], ["gh", "pr", "merge"]]
allow = [["git", "push", "origin", "refs/apk2/proposals/*:refs/heads/apk2/*"]]
```

This abbreviated hook policy illustrates the format. `init` generates the
full default deny list. The accepted ref defaults to the resolved origin
branch during initialization when available.

Omit `-- /absolute/checker` to run the committed checks in file order. `gate`
and `propose` read policy from `--base`. Repeated `--check NAME` selects checks
while retaining file order. The first failing check stops the run. `policy`
is the Git blob ID and `checks` records each attempted name and exit code.
Exit 1 rejects the candidate. A start failure, interruption, or another
nonzero exit returns `ERROR`.

A protected change needs a separate PR and owner approval. Add
`--protected-change` only when every selected path is protected. The report
then sets `protected_change` to `true`. A mixed selection is blocked. The manual
checker form is available for base commits without a policy.

## Claude Code hook

`apk2 hook claude` reads the [PreToolUse event](https://code.claude.com/docs/en/hooks#pretooluse)
and the committed `HEAD` policy. A blocked Bash command exits 2 and its stderr
reaches Claude. Other tools proceed. The standard transfer is a single push
from a proposal ref to its namespace on `origin`, with force options excluded.
If Claude settings already exist, an owner can add the hook explicitly.
`apk2` must be on the Claude session's `PATH`, or the hook blocks every Bash
command.

Direct `gh api` reads can use options such as `--jq`, `-H` and `--paginate`.
The hook blocks any argument beginning with `-X`, `--method`, `-f`, `-F`,
`--field`, `--raw-field` or `--input`, wherever it occurs in the command.
This rule also covers absolute paths to `gh` and applies before policy
allowlists.

The hook catches accidental direct commands. Scripts, aliases and subprocesses
can run outside its check. GitHub enforces repository permissions.

## Workflow in six commands

Run the first command in the repository root. Before command two, the owner
adds the project check to the policy and commits the setup. Edit the intended
file before command four. Run the last command in a fresh clone after the owner
accepts the proposed commit.

```sh
apk2 init --root "$PWD" --identity github.com/owner/repo
apk2 task check
apk2 task decide --decision "Run the pilot" --reason "Fixture ready" --by owner --evidence "Review 42" --next "Review the proposal"
apk2 propose --root "$PWD" --identity github.com/owner/repo --base "$(git rev-parse HEAD)" --source-ref refs/heads/main --proposal pilot --message "Pilot change" --path TASK.md --path record.txt
git push origin refs/apk2/proposals/pilot:refs/heads/apk2/pilot
apk2 task view
```

## Task note

Keep the task note in a regular UTF-8 Markdown file in the repository. Supply
its relative path with `--note` or configure `note` in the `HEAD` policy.
Run these examples from the repository root. An explicit `--root` also
selects the target repository when the current directory is elsewhere.

```sh
apk2 task check --root "$PWD" --identity github.com/OWNER/REPO --note TASK.md
apk2 task view --root "$PWD" --identity github.com/OWNER/REPO --note TASK.md
apk2 task decide --root "$PWD" --identity github.com/OWNER/REPO --note TASK.md \
  --decision "Run the pilot locally" --reason "Keep review with the owner" \
  --by "owner" --evidence "Review comment 42" --next "Run the fixture checks"
```

The note uses these sections, once each and in order.

```markdown
## Goal and acceptance
- The fixture checks pass.

## Decisions
| Decision | Reason | Decided by | Evidence |
| --- | --- | --- | --- |
| none so far | none so far | none so far | none so far |

## Scope of approval
Allowed:
- Run local fixture checks.
Not allowed:
- Merge the pull request.

## Next step
- Ask the owner whether to run the pilot locally.
```

`check` emits JSON with `state`, `note`, and line-numbered `violations`.
The `apk2 state` section at the top of `view` lists proposals as `local`,
`transferred`, `remote-differs` or `merged`. For open proposals it also
compares the changed paths with the worktree and shows up to five differences.
`remote-differs` suggests pushing the pending revision to update the open pull
request. The `Next action` takes precedence over the next step in the note.
The remote state reflects the last fetch or push. The command reads local Git
data and leaves the checkout as it is. When no proposal is open, it compares
the accepted note with the note in the newest archived proposal (highest
committer date, then name in ascending order). If the bytes match, the state
is `merged and synced`: wait for the owner's next task and leave the note
alone. Once the owner changes the accepted note, follow its next step.

`view` emits a deterministic view with the note path and line for each item.
Decisions present at `--accepted-at REF` are `accepted`. Other decisions are
`proposed`. Without an explicit ref, apk2 uses `accepted_ref` from the
`HEAD` policy, then `refs/remotes/origin/HEAD` if the field is absent. Use
`--accepted-at` if the configured or default ref cannot be resolved. An unresolved ref or a
view over 16,000 characters returns `BLOCKED` with no partial view.

`decide` records the decision in the working copy and optionally replaces the
next step. For both new and replacement decisions, use the exact owner login
from the committed policy identity for what the owner said, or `--by agent`
for your own assumptions. Other authors are blocked before writing the note.
Existing rows retain their validity. The view marks agent rows with
`[agent assumption]` and counts proposed assumptions until the owner confirms
them by merging. It emits JSON with `state`, `note`, and `decision_line`. Use
`--supersedes LINE` with all four decision fields to replace a decision at
the line reported by `task view`. Use `--next TEXT` on its own to update
only the next step. In that case `decision_line` is null. The decision
is `proposed` until its row appears at the accepted ref. The agent calls
`task decide` as soon as the owner makes a decision. A future pilot will test
whether agents do this reliably. The command replaces only the note and
preserves its permissions.

Exit codes are 0 for `PASS`, 1 for `REJECTED`, 2 for `ERROR`, and 3 for `BLOCKED`.

## Python reference examples

Git and Python 3 are sufficient to run these examples.

```sh
python3 -m unittest discover -s tests -v
```

The examples establish the following acceptance targets.

| Contract | Successful control | Counterexample |
| --- | --- | --- |
| Exact candidate | Selected source and its dependency pass in a clean tree | Working tree passes but candidate missing the dependency fails |
| Foreign staging | Selected commit contains its tested tree and foreign staging survives | Foreign file must retain its baseline contents in the commit |
| Owner decision | A work-branch note matches an independently supplied approval receipt | Missing receipt or expanded scope cannot establish approval |
| Result handling | A complete successful check permits integration | Failed check, crashed checker or absent evidence prevents integration |

These examples verify fixture behavior and Git mechanics. They do not certify an
apk2 executable. Once an executable exists, its normal entry points must satisfy
the same observations, including tests that fail against a deliberately defective
implementation. The two small reference predicates make the expected decision
rules executable without defining a public CLI or a persistent data schema.

The owner-decision example proposes a clarification to [specification version 3](docs/plan/VERFASSUNG_FASSUNG_3.md).
A decision explicitly granted during an open task may be carried on its work
branch. Its authority comes from an independently verifiable owner grant. The
main branch records integrated project decisions. A self-authored note supplies
context but cannot authenticate its own approval. The host's authentication and
scope binding still need a real integration test.

The result example assumes a checker that documents exit 1 as a completed failed
check and other nonzero codes as execution errors. Future adapters must honor
their own documented checker contracts. Missing mandatory evidence always stops
integration.

No remote repository or credentials are needed for these tests. GitHub authority,
push recovery, concurrency, malicious project code and distribution installation
need separate acceptance coverage when those capabilities are introduced.

This package follows the owner-approved four-contract slice from 26 November
2026. It supplies requirements for the next prototype. Product benefit,
time/token savings and an independently assessed chat switch remain unmeasured.

## Confirmed local-first scope

The owner confirmed in the Codex chat on 26 November 2026 that the first
prototype prepares and checks changes locally. The owner transfers proposals
to GitHub. An apk2-owned push, its operation journal and push recovery are
deferred until a concrete need is demonstrated. This decision limits apk2's
features; it does not isolate an agent running with the owner's credentials.

The owner reported a successful local run of all four examples. A subsequent
agent-run verification at bd5182a also passed all four tests on macOS.
Repository identity and foreign-worktree reference examples have now passed
locally. Linux execution and an independently assessed chat switch remain
unverified.

## Repository discovery examples and Linux check

Four additional examples cover two real local clones with differently spelled
GitHub remotes, a different repository, unsupported remote formats, an ordinary
subdirectory, an independently initialized nested repository, and an ignored
child inside a foreign working tree. All remote names are fixture data; the
tests perform no network requests.

The reference identity comparison supports HTTPS, scp-style, and
`ssh://git@github.com/OWNER/REPO.git` URLs. Omitting the SSH port or specifying
`:22` yields the same identity as the equivalent HTTPS and scp-style URLs.
Other explicit SSH ports, other hosts, and unsupported formats are rejected.
The Rust CLI tests cover these identity forms through the candidate gate.
Root discovery compares Git's result with an independently supplied expected
workspace root. A caller must not infer the expected root from the same unchecked
discovery result.

The foreign-child example first observes a successful empty Git file listing
despite a real file being present, then requires rejection of the foreign root.
The nested-repository example confirms the inner root is accepted for the inner
workspace and rejected when the outer workspace was expected. These are mutation
boundary examples. Diagnostic file-scan fallback remains a separate behavior.

The workflow in .github/workflows/contracts.yml runs the full test suite on
Ubuntu with Python 3.11. It grants read-only repository permission and disables
persisted checkout credentials. The owner transfers the local commits, then
checks the Acceptance contracts workflow on the updated PR. Workflow success
provides Linux evidence for these examples. Enforcement as a required check and
isolation from owner credentials require separate host configuration.

Local preparation used the existing unittest harness and adds no dependencies.
The independent chat-switch assessment remains open. The owner must keep its
answer key outside the agent's accessible context.
