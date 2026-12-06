use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::blob_batch::BlobBatch;

pub const DEFAULT_HOOK_DENY: &[&[&str]] = &[
    &["git", "commit"],
    &["git", "push"],
    &["git", "reset"],
    &["git", "rebase"],
    &["git", "merge"],
    &["git", "cherry-pick"],
    &["git", "revert"],
    &["git", "tag"],
    &["git", "update-ref"],
    &["git", "clean"],
    &["git", "branch", "-D"],
    &["git", "branch", "-f"],
    &["gh", "pr", "merge"],
    &["gh", "release"],
    &["gh", "ruleset"],
    &["gh", "repo", "edit"],
    &["gh", "api", "-X"],
    &["gh", "api", "--method"],
];
pub const DEFAULT_HOOK_ALLOW: &[&[&str]] = &[&[
    "git",
    "push",
    "origin",
    "refs/apk2/proposals/*:refs/heads/apk2/*",
]];

pub fn is_git_push(words: &[String]) -> bool {
    matches!(words, [git, verb, ..] if git == "git" && verb == "push")
}

pub struct Git<'a> {
    directory: &'a Path,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CheckoutEntry {
    Ref,
    Index,
    Worktree,
    Ignored,
}

type CheckoutKey = (CheckoutEntry, Vec<u8>);

pub struct CheckoutSnapshot(BTreeMap<CheckoutKey, Vec<u8>>);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct CheckoutChange<'a> {
    prefix: &'static str,
    path: &'a [u8],
}

impl std::fmt::Display for CheckoutChange<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}{}",
            self.prefix,
            String::from_utf8_lossy(self.path).escape_debug()
        )
    }
}

impl CheckoutSnapshot {
    pub fn changes<'a>(&'a self, after: &'a Self) -> BTreeSet<CheckoutChange<'a>> {
        let different = self
            .0
            .iter()
            .filter_map(|(key, value)| (after.0.get(key) != Some(value)).then_some(key));
        let added = after.0.keys().filter(|key| !self.0.contains_key(*key));
        different
            .chain(added)
            .map(|(entry, path)| CheckoutChange {
                prefix: match entry {
                    CheckoutEntry::Ref => "ref:",
                    CheckoutEntry::Index => "index:",
                    CheckoutEntry::Worktree | CheckoutEntry::Ignored => "",
                },
                path,
            })
            .collect()
    }
}

impl<'a> Git<'a> {
    pub fn new(directory: &'a Path) -> Self {
        Self { directory }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        command.current_dir(self.directory);
        for (key, _) in std::env::vars_os() {
            if key.as_bytes().starts_with(b"GIT_") {
                command.env_remove(key);
            }
        }
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_NO_LAZY_FETCH", "1");
        command
    }

    fn output(&self, command: &mut Command, action: &str) -> io::Result<Vec<u8>> {
        Self::checked_output(command.output()?, action)
    }

    fn checked_output(output: Output, action: &str) -> io::Result<Vec<u8>> {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(io::Error::other(format!("git {action}: {}", stderr.trim())));
        }
        Ok(output.stdout)
    }

    pub fn root(&self) -> io::Result<PathBuf> {
        let output = self.output(
            self.command().args(["rev-parse", "--show-toplevel"]),
            "rev-parse",
        )?;
        let path = output.strip_suffix(b"\n").unwrap_or(&output);
        Path::new(OsStr::from_bytes(path)).canonicalize()
    }

    pub fn origin(&self) -> io::Result<String> {
        let output = self.output(
            self.command().args(["remote", "get-url", "origin"]),
            "remote get-url",
        )?;
        let url = output.strip_suffix(b"\n").unwrap_or(&output);
        String::from_utf8(url.to_vec()).map_err(io::Error::other)
    }

    pub fn origin_default_ref(&self) -> io::Result<Option<String>> {
        Ok(self
            .symbolic_target("refs/remotes/origin/HEAD")?
            .filter(|target| {
                target.starts_with("refs/remotes/origin/") && self.commit(target).is_ok()
            }))
    }

    pub fn commit(&self, base: &str) -> io::Result<String> {
        let output = self.output(
            self.command()
                .args(["rev-parse", "--verify", &format!("{base}^{{commit}}")]),
            "rev-parse",
        )?;
        object_id(&output)
    }

    pub fn resolve_accepted_commit(&self, revision: &str) -> io::Result<String> {
        let output = self.output(
            self.command().args([
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ]),
            "rev-parse",
        )?;
        object_id(&output)
    }

    pub fn blob_at(&self, commit: &str, path: &str) -> io::Result<Option<(String, Vec<u8>)>> {
        let output = self.output(
            self.command().args([
                "--literal-pathspecs",
                "ls-tree",
                "-z",
                "--full-tree",
                commit,
                "--",
                path,
            ]),
            "ls-tree",
        )?;
        if output.is_empty() {
            return Ok(None);
        }
        let (entry, _) = split_entry(&output, b'\t')?;
        let id = entry
            .strip_prefix(b"100644 blob ")
            .or_else(|| entry.strip_prefix(b"100755 blob "))
            .ok_or_else(|| io::Error::other("expected a regular policy blob"))?;
        let id = object_id(id)?;
        let bytes = self.output(self.command().args(["cat-file", "blob", &id]), "cat-file")?;
        Ok(Some((id, bytes)))
    }

    pub fn note_at(&self, commit: &str, path: &Path) -> io::Result<Option<String>> {
        let entry = self.output(
            self.command()
                .args([
                    "--literal-pathspecs",
                    "ls-tree",
                    "--full-tree",
                    "-z",
                    commit,
                    "--",
                ])
                .arg(path),
            "ls-tree",
        )?;
        if !entry.starts_with(b"100644 blob ") && !entry.starts_with(b"100755 blob ") {
            return Ok(None);
        }
        let mut object = OsString::from(format!("{commit}:"));
        object.push(path);
        let contents = self.output(self.command().arg("show").arg(object), "show")?;
        String::from_utf8(contents)
            .map(Some)
            .map_err(io::Error::other)
    }

    pub fn validate_ref(&self, name: &str) -> io::Result<()> {
        self.output(
            self.command().args(["check-ref-format", name]),
            "check-ref-format",
        )?;
        Ok(())
    }

    pub fn is_symbolic_ref(&self, name: &str) -> io::Result<bool> {
        Ok(!self
            .optional_head(&["symbolic-ref", "-q", name])?
            .is_empty())
    }

    pub fn read_ref(&self, name: &str) -> io::Result<Option<String>> {
        let output = self.output(
            self.command()
                .args(["for-each-ref", "--format=%(refname)%00%(objectname)", name]),
            "for-each-ref",
        )?;
        // Revision parsing can fall back to a tag with a similar name.
        for line in output.split(|byte| *byte == b'\n') {
            if let Some(id) = line
                .strip_prefix(name.as_bytes())
                .and_then(|rest| rest.strip_prefix(b"\0"))
            {
                return object_id(id).map(Some);
            }
        }
        Ok(None)
    }

    pub fn symbolic_target(&self, name: &str) -> io::Result<Option<String>> {
        let output = self.optional_head(&["symbolic-ref", "-q", name])?;
        let target = String::from_utf8(output).map_err(io::Error::other)?;
        Ok((!target.is_empty()).then(|| target.trim_end_matches('\n').to_owned()))
    }

    pub fn fetch_branch(&self, branch: &str) -> io::Result<String> {
        // Network operations need the user's credential helpers. Reject global URL rewrites.
        let network = || {
            let mut command = self.command();
            command.env_remove("GIT_CONFIG_GLOBAL");
            command
        };
        let url = self.output(
            network().args(["remote", "get-url", "origin"]),
            "remote get-url",
        )?;
        if url.strip_suffix(b"\n").unwrap_or(&url) != self.origin()?.as_bytes() {
            return Err(io::Error::other(
                "origin URL changes under the network Git configuration",
            ));
        }
        let head = || {
            let raw = self.output(
                network().args(["ls-remote", "--exit-code", "--refs", "origin", branch]),
                "ls-remote",
            )?;
            let (oid, name) = split_entry(&raw, b'\t')?;
            if name.strip_suffix(b"\n") != Some(branch.as_bytes()) {
                return Err(io::Error::other("unexpected remote ref"));
            }
            object_id(oid)
        };
        let before = head()?;
        // Download objects without publishing FETCH_HEAD or changing a remote-tracking ref.
        self.output(
            network().args([
                "fetch",
                "--no-tags",
                "--no-prune",
                "--no-prune-tags",
                "--no-write-fetch-head",
                "--no-auto-maintenance",
                "--no-recurse-submodules",
                "--refmap=",
                "origin",
                branch,
            ]),
            "fetch",
        )?;
        if before != head()? || self.commit(&before)? != before {
            return Err(io::Error::other("accepted branch changed during fetch"));
        }
        Ok(before)
    }

    pub fn is_ancestor(&self, before: &str, after: &str) -> io::Result<bool> {
        let output = self
            .command()
            .args(["merge-base", "--is-ancestor", before, after])
            .output()?;
        if output.status.code() == Some(1) {
            return Ok(false);
        }
        Self::checked_output(output, "merge-base").map(|_| true)
    }

    fn checkout_status(&self, options: &[&str]) -> io::Result<Vec<u8>> {
        self.output(
            self.command()
                .args([
                    "--no-optional-locks",
                    "-c",
                    "core.fsmonitor=false",
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--untracked-files=all",
                ])
                .args(options),
            "status",
        )
    }

    pub fn sync_conflicts(&self, before: &str, after: &str) -> io::Result<Vec<String>> {
        let expected = self.output(
            self.command()
                .args(["ls-tree", "-rz", "--full-tree", after]),
            "ls-tree",
        )?;
        let entries = nul_entries(&expected)
            .map(|entry| split_entry(entry, b'\t').map(|(data, path)| (path, data)))
            .collect::<io::Result<BTreeMap<_, _>>>()?;
        let status = self.checkout_status(&["--no-renames"])?;
        let mut conflicts = BTreeSet::new();
        let index = self.output(self.command().args(["ls-files", "-v", "-z"]), "ls-files")?;
        for entry in nul_entries(&index) {
            let (flag, name) = split_entry(entry, b' ')?;
            if flag == b"S" || flag.first().is_some_and(u8::is_ascii_lowercase) {
                conflicts.insert(Path::new(OsStr::from_bytes(name)));
            }
        }
        for entry in nul_entries(&status) {
            let [index, _, b' ', name @ ..] = entry else {
                return Err(io::Error::other("invalid Git status entry"));
            };
            let path = Path::new(OsStr::from_bytes(name));
            let expected = entries.get(name).copied();
            let current = fs::symlink_metadata(self.directory.join(path));
            let same = match current {
                Ok(metadata) if metadata.is_file() => match expected {
                    Some(expected) => {
                        let executable = metadata.mode() & 0o100 != 0;
                        let prefix: &[u8] = if executable {
                            b"100755 blob "
                        } else {
                            b"100644 blob "
                        };
                        match expected.strip_prefix(prefix) {
                            Some(id) => self.hash_worktree_files(&[name])?[0].as_bytes() == id,
                            None => false,
                        }
                    }
                    None => false,
                },
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    expected.is_none()
                }
                Ok(_) => false,
                Err(error) => return Err(error),
            };
            let staged = if matches!(index, b' ' | b'?') {
                true
            } else {
                self.output(
                    self.command()
                        .args([
                            "--no-optional-locks",
                            "--literal-pathspecs",
                            "diff",
                            "--cached",
                            "--no-renames",
                            "--name-only",
                            "-z",
                            after,
                            "--",
                        ])
                        .arg(path),
                    "diff --cached",
                )?
                .is_empty()
            };
            if !same || !staged {
                conflicts.insert(path);
            }
        }
        let changes = self.changed_paths(before, after)?;
        let ignore_case =
            self.optional_head(&["config", "--bool", "core.ignorecase"])? == b"true\n";
        let comparable = |path: &Path| {
            if ignore_case {
                PathBuf::from(path.to_string_lossy().to_lowercase())
            } else {
                path.to_owned()
            }
        };
        let changes: Vec<_> = changes.iter().map(|path| comparable(path)).collect();
        let ignored = self.ignored_paths()?;
        for path in nul_entries(&ignored).map(|name| Path::new(OsStr::from_bytes(name))) {
            let key = comparable(path);
            if changes
                .iter()
                .any(|change| key.starts_with(change) || change.starts_with(&key))
            {
                conflicts.insert(path);
            }
        }
        Ok(conflicts
            .into_iter()
            .map(|path| path.to_string_lossy().escape_debug().to_string())
            .collect())
    }

    pub fn sync_install(
        &self,
        branch: &str,
        accepted: &str,
        before: &str,
        tracking: Option<&str>,
        after: &str,
    ) -> io::Result<(Vec<String>, Vec<String>)> {
        let mut updates =
            format!("start\noption no-deref\nupdate {branch} {after} {before}\noption no-deref\n");
        match tracking {
            Some(previous) => updates.push_str(&format!("update {accepted} {after} {previous}\n")),
            None => updates.push_str(&format!("create {accepted} {after}\n")),
        }
        let proposals = self.output(
            self.command().args([
                "for-each-ref",
                "--format=%(refname) %(objectname) %(symref)",
                "refs/apk2/proposals/",
            ]),
            "for-each-ref",
        )?;
        let mut deleted = Vec::new();
        let mut unmerged = Vec::new();
        for line in std::str::from_utf8(&proposals)
            .map_err(io::Error::other)?
            .lines()
        {
            let mut fields = line.split_ascii_whitespace();
            let (Some(name), Some(oid)) = (fields.next(), fields.next()) else {
                return Err(io::Error::other("invalid proposal ref listing"));
            };
            if fields.next().is_none() && self.is_ancestor(oid, after)? {
                updates.push_str(&format!("option no-deref\ndelete {name} {oid}\n"));
                deleted.push(name.to_owned());
            } else {
                unmerged.push(name.to_owned());
            }
        }
        updates.push_str("prepare\n");
        let mut child = self
            .command()
            .args(["update-ref", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let result = (|| {
            input.write_all(updates.as_bytes())?;
            for expected in ["start: ok\n", "prepare: ok\n"] {
                let mut line = String::new();
                output.read_line(&mut line)?;
                if line != expected {
                    return Err(io::Error::other("could not lock refs for sync"));
                }
            }
            // Ref locks protect the compare-and-swap while Git installs the checked tree.
            self.output(
                self.command().args(["read-tree", "--reset", "-u", after]),
                "read-tree",
            )?;
            input.write_all(b"commit\n")?;
            Ok::<_, io::Error>(())
        })();
        drop(input);
        Self::checked_output(child.wait_with_output()?, "update-ref")?;
        result?;
        if !self.checkout_status(&["--no-renames"])?.is_empty() {
            return Err(io::Error::other("checkout is still dirty after sync"));
        }
        Ok((deleted, unmerged))
    }

    pub fn checkout_snapshot(&self, scratch: &Path) -> io::Result<CheckoutSnapshot> {
        let mut entries = BTreeMap::<CheckoutKey, Vec<u8>>::new();
        let mut head = self.optional_head(&["symbolic-ref", "-q", "HEAD"])?;
        head.push(0);
        head.extend(self.optional_head(&["rev-parse", "--verify", "-q", "HEAD"])?);
        entries.insert((CheckoutEntry::Ref, b"HEAD".to_vec()), head);

        let refs = self.output(
            self.command().args([
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(symref)",
            ]),
            "for-each-ref",
        )?;
        for entry in refs
            .split(|&byte| byte == b'\n')
            .filter(|entry| !entry.is_empty())
        {
            let (name, value) = split_entry(entry, 0)?;
            // The candidate depends only on the base ID, so an IDE auto-fetch must not cause ERROR.
            if !name.starts_with(b"refs/apk2/proposals/") && !name.starts_with(b"refs/remotes/") {
                entries.insert((CheckoutEntry::Ref, name.to_vec()), value.to_vec());
            }
        }

        let index = self.output(
            self.command().args(["ls-files", "--stage", "-z"]),
            "ls-files --stage",
        )?;
        for entry in nul_entries(&index) {
            let (metadata, path) = split_entry(entry, b'\t')?;
            let value = entries
                .entry((CheckoutEntry::Index, path.to_vec()))
                .or_default();
            value.extend_from_slice(metadata);
            value.push(0);
        }

        let inside_scratch = scratch.strip_prefix(self.directory).ok();
        let status = self.checkout_status(&[])?;
        let mut status_entries = nul_entries(&status);
        let mut files = Vec::new();
        while let Some(entry) = status_entries.next() {
            let [x, y, b' ', path @ ..] = entry else {
                return Err(io::Error::other("invalid Git status entry"));
            };
            let original = if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
                Some(
                    status_entries
                        .next()
                        .ok_or_else(|| io::Error::other("missing Git rename source"))?,
                )
            } else {
                None
            };
            for path in std::iter::once(path).chain(original) {
                let relative = Path::new(OsStr::from_bytes(path));
                if inside_scratch.is_some_and(|scratch| relative.starts_with(scratch)) {
                    continue;
                }
                let absolute = self.directory.join(relative);
                let mut value = vec![*x, *y];
                match fs::symlink_metadata(&absolute) {
                    Ok(metadata) if metadata.is_file() => {
                        value.extend(metadata.mode().to_be_bytes());
                        files.push(path);
                    }
                    Ok(metadata) if metadata.is_symlink() => {
                        // Compare the link itself without reading its target.
                        value.extend(metadata.mode().to_be_bytes());
                        value.extend_from_slice(fs::read_link(&absolute)?.as_os_str().as_bytes());
                    }
                    // Git can report opaque directory entries, such as a nested repository.
                    Ok(metadata) => value.extend(metadata_fingerprint(&metadata)),
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                        ) => {}
                    Err(error) => return Err(error),
                }
                entries.insert((CheckoutEntry::Worktree, path.to_vec()), value);
            }
        }
        for (path, blob) in files.iter().zip(self.hash_worktree_files(&files)?) {
            entries
                .get_mut(&(CheckoutEntry::Worktree, path.to_vec()))
                .expect("the status entry was recorded")
                .extend_from_slice(blob.as_bytes());
        }

        let ignored = self.ignored_paths()?;
        for path in nul_entries(&ignored) {
            let relative = Path::new(OsStr::from_bytes(path));
            if !inside_scratch.is_some_and(|scratch| relative.starts_with(scratch)) {
                let metadata = fs::symlink_metadata(self.directory.join(relative))?;
                entries.insert(
                    (CheckoutEntry::Ignored, path.to_vec()),
                    metadata_fingerprint(&metadata),
                );
            }
        }
        Ok(CheckoutSnapshot(entries))
    }

    fn ignored_paths(&self) -> io::Result<Vec<u8>> {
        self.output(
            self.command().args([
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "-z",
            ]),
            "ls-files --ignored",
        )
    }

    fn optional_head(&self, arguments: &[&str]) -> io::Result<Vec<u8>> {
        let output = self.command().args(arguments).output()?;
        if output.status.code() == Some(1) {
            return Ok(Vec::new());
        }
        Self::checked_output(output, arguments[0])
    }

    fn hash_worktree_files(&self, paths: &[&[u8]]) -> io::Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut input = Vec::new();
        for path in paths {
            // --stdin-paths accepts Git's C-style quoting, including octal bytes.
            input.push(b'"');
            for byte in *path {
                write!(input, "\\{byte:03o}")?;
            }
            input.extend_from_slice(b"\"\n");
        }
        let mut child = self
            .command()
            .args(["hash-object", "--no-filters", "--stdin-paths"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let output = std::thread::scope(|scope| {
            let writer = scope.spawn(move || stdin.write_all(&input));
            let output = Self::checked_output(child.wait_with_output()?, "hash-object")?;
            writer.join().expect("write to Git stdin")?;
            Ok::<_, io::Error>(output)
        })?;
        let hashes = output
            .strip_suffix(b"\n")
            .unwrap_or(&output)
            .split(|&byte| byte == b'\n')
            .map(object_id)
            .collect::<io::Result<Vec<_>>>()?;
        if paths.len() != hashes.len() {
            return Err(io::Error::other(
                "Git hash-object returned the wrong number of blob IDs",
            ));
        }
        Ok(hashes)
    }

    pub fn create_commit(&self, tree: &str, parent: &str, message: &str) -> io::Result<String> {
        let output = self.output(
            self.command()
                .args(["commit-tree", tree, "-p", parent, "-m", message]),
            "commit-tree",
        )?;
        object_id(&output)
    }

    pub fn is_linear_revision(&self, base: &str, commit: &str) -> io::Result<bool> {
        let output = self.output(
            self.command().args([
                "rev-list",
                "--first-parent",
                "--parents",
                commit,
                &format!("^{base}"),
            ]),
            "rev-list",
        )?;
        let history = String::from_utf8(output).map_err(io::Error::other)?;
        let mut next = commit;
        for line in history.lines() {
            let mut fields = line.split_ascii_whitespace();
            match (fields.next(), fields.next(), fields.next()) {
                (Some(current), Some(parent), None) if current == next => next = parent,
                _ => return Ok(false),
            }
        }
        Ok(commit != base && next == base)
    }

    pub fn matches_commit(
        &self,
        commit: &str,
        tree: &str,
        parent: Option<&str>,
        message: &str,
    ) -> io::Result<bool> {
        let output = self.output(self.command().args(["cat-file", "-t", commit]), "cat-file")?;
        if output != b"commit\n" {
            return Ok(false);
        }
        let raw = self.output(
            self.command().args(["cat-file", "commit", commit]),
            "cat-file",
        )?;
        let Some(separator) = raw.windows(2).position(|bytes| bytes == b"\n\n") else {
            return Err(io::Error::other("missing Git commit header"));
        };
        let mut headers = raw[..separator].split(|byte| *byte == b'\n');
        let matches_tree =
            headers.next().and_then(|line| line.strip_prefix(b"tree ")) == Some(tree.as_bytes());
        let mut parents = headers.filter_map(|line| line.strip_prefix(b"parent "));
        let matches_parent = parent.is_none_or(|parent| {
            parents.next() == Some(parent.as_bytes()) && parents.next().is_none()
        });
        let same_message = std::str::from_utf8(&raw[separator + 2..])
            .is_ok_and(|actual| actual.trim_end_matches('\n') == message.trim_end_matches('\n'));
        Ok(matches_tree && matches_parent && same_message)
    }

    pub fn publish_proposal(
        &self,
        source: &str,
        base: &str,
        target: &str,
        commit: &str,
        existing: Option<&str>,
    ) -> io::Result<()> {
        let operation = match existing {
            Some(old) if old == commit => format!("verify {target} {old}"),
            Some(old) => format!("update {target} {commit} {old}"),
            None => format!("create {target} {commit}"),
        };
        let input = format!(
            "start\noption no-deref\nverify {source} {base}\noption no-deref\n{operation}\nprepare\ncommit\n"
        );
        let mut child = self
            .command()
            .args(["update-ref", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let written = child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(input.as_bytes());
        Self::checked_output(child.wait_with_output()?, "update-ref")?;
        written
    }

    pub fn candidate(&self, base: &str, paths: &[PathBuf], index: &Path) -> io::Result<String> {
        let indexed = || {
            let mut git = self.command();
            git.env("GIT_INDEX_FILE", index);
            git
        };
        self.output(indexed().args(["read-tree", base]), "read-tree")?;
        self.output(
            indexed()
                .args(["--literal-pathspecs", "add", "--"])
                .args(paths),
            "add",
        )?;
        object_id(&self.output(indexed().arg("write-tree"), "write-tree")?)
    }

    pub fn changed_paths(&self, base: &str, tree: &str) -> io::Result<Vec<PathBuf>> {
        let output = self.output(
            self.command().args([
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                base,
                tree,
                "--",
            ]),
            "diff",
        )?;
        Ok(nul_entries(&output)
            .map(|path| PathBuf::from(OsStr::from_bytes(path)))
            .collect())
    }

    pub fn materialize(&self, tree: &str, checkout: &Path) -> io::Result<()> {
        let listing = self.output(
            self.command().args(["ls-tree", "-rz", "--full-tree", tree]),
            "ls-tree",
        )?;
        // Read blobs directly so checkout filters cannot change the tested bytes.
        let mut batch = BlobBatch::start(&mut self.command())?;
        for entry in listing
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
                return Err(io::Error::other("invalid Git tree entry"));
            };
            let (metadata, path) = entry.split_at(tab);
            let path = Path::new(OsStr::from_bytes(&path[1..]));
            if path.as_os_str().is_empty() || path.components().any(|part| {
                !matches!(part, Component::Normal(name) if !name.as_bytes().eq_ignore_ascii_case(b".git"))
            }) {
                return Err(io::Error::other("unsafe path in Git tree"));
            }
            let mut fields = metadata.split(|byte| *byte == b' ');
            let permissions = match (fields.next(), fields.next()) {
                (Some(b"100644"), Some(b"blob")) => 0o644,
                (Some(b"100755"), Some(b"blob")) => 0o755,
                _ => return Err(io::Error::other(
                    "candidate contains an unsupported Git entry; only regular files are supported",
                )),
            };
            let blob = fields
                .next()
                .ok_or_else(|| io::Error::other("missing Git blob ID"))?;
            let blob = object_id(blob)?;
            let destination = checkout.join(path);
            fs::create_dir_all(destination.parent().expect("path is below checkout"))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(permissions)
                .open(destination)?;
            batch.copy_blob(&blob, &mut file)?;
        }
        batch.finish()
    }
}

fn nul_entries(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
}

fn split_entry(entry: &[u8], separator: u8) -> io::Result<(&[u8], &[u8])> {
    let position = entry
        .iter()
        .position(|&byte| byte == separator)
        .ok_or_else(|| io::Error::other("invalid Git snapshot entry"))?;
    Ok((&entry[..position], &entry[position + 1..]))
}

fn metadata_fingerprint(metadata: &fs::Metadata) -> Vec<u8> {
    [
        metadata.size().to_be_bytes(),
        metadata.mtime().to_be_bytes(),
        metadata.mtime_nsec().to_be_bytes(),
    ]
    .concat()
}

pub fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn object_id(output: &[u8]) -> io::Result<String> {
    let id = std::str::from_utf8(output.strip_suffix(b"\n").unwrap_or(output))
        .map_err(io::Error::other)?;
    if !is_object_id(id) {
        return Err(io::Error::other("invalid Git object ID"));
    }
    Ok(id.to_owned())
}

pub fn github_identity(url: &str) -> Option<String> {
    const PREFIXES: [&str; 4] = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
        "ssh://git@github.com:22/",
    ];
    let lower = url.to_ascii_lowercase();
    let prefix = PREFIXES.iter().find(|prefix| lower.starts_with(**prefix))?;
    let name = &url[prefix.len()..];
    let (owner, repo) = name.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    };
    if !valid(owner) || !valid(repo) {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name);
    Some(format!("github.com/{}", name.to_ascii_lowercase()))
}
