# Install apk2 0.5.0

The release packages are built and tested by apk2 CI on `main`. Both archives contain the `apk2` executable and a `SOURCE_COMMIT` file. You need Git to run apk2.

## Verify and unpack the archive

Download the archive for your platform and `SHA256SUMS` into the same folder. Open a terminal in that folder. The first line below selects the archive for a Mac with Apple Silicon. On x86-64 Linux, use `apk2-v0.5.0-Linux-X64.tar.gz`.

```sh
archive=apk2-v0.5.0-macOS-ARM64.tar.gz
release_commit=$(git ls-remote https://github.com/vfi64/apk2.git 'refs/tags/v0.5.0^{}' | awk '{print $1}')
test -n "$release_commit" &&
  awk -v file="$archive" '$2 == file { print }' SHA256SUMS | shasum -a 256 -c - &&
  test "$(tar -xOzf "$archive" SOURCE_COMMIT)" = "$release_commit" &&
  mkdir apk2-v0.5.0 &&
  tar -xzf "$archive" -C apk2-v0.5.0 &&
  test -x apk2-v0.5.0/apk2
```

The checksum check should report `OK`. The executable is at `apk2-v0.5.0/apk2`. Add the absolute path of that directory to the `PATH` of the environment that launches Claude Code. Open a new Claude Code session and confirm that `apk2 --help` works in its shell. The generated hook blocks Bash calls when it cannot start `apk2`.

## Upgrade from 0.4.0

Replace the existing apk2 executable with the verified v0.5.0 binary, or point your existing symlink to it. Confirm that `apk2 --help` works from the shell that launches Claude Code.

In an already initialized repository:

- The line “After `apk2 sync`, set the next step with `apk2 task decide --next` before further work.” is removed.
- The line “Use the owner's login in `--by` only for what the owner said; record your own assumptions with `--by agent`.” is added.

Add this change to `.apk2/AGENT_RULES.md` through an owner proposal, because `apk2 init` skips existing files. A `.gitignore` newly created by `apk2 init` must also be checked in through a proposal. `--by` requires the owner login exactly as it appears in the identity of the committed policy (lowercase).

The `apk2 state` section of `apk2 task view` takes precedence over the note's next step. Merged proposals are archived by `apk2 sync`. When the accepted task note has not changed, `task view` says that the task waits for the owner's next task. Agent assumptions are marked in the view until the owner confirms them by merging.

## Set up a repository before starting the agent

1. From the repository root, run `apk2 init --root "$PWD" --identity github.com/OWNER/REPO` with the actual GitHub owner and repository names in lowercase.
2. The owner adds the repository's checks to `.apk2/policy.toml`, reviews the generated files, and merges the setup, including the policy and `.claude/settings.json`, into the repository's main branch. If Claude settings already exist, the owner adds the PreToolUse hook to those settings before merging. Point the agent instructions to `.apk2/AGENT_RULES.md`.
3. Start the agent from a checkout containing the merged setup. Begin with `apk2 task view`.

The hook guards against accidental shell commands. GitHub enforces repository permissions. The release assets include the Apache 2.0 license. [Workflow and command reference](https://github.com/vfi64/apk2/blob/v0.5.0/README.md#workflow-in-six-commands)
