use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::{nul_entries, split_entry, Git};

pub struct SyncedRefs {
    pub deleted: Vec<String>,
    pub archived: Vec<String>,
    pub unmerged: Vec<String>,
}

impl<'a> Git<'a> {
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
    ) -> io::Result<SyncedRefs> {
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
        let mut archived = Vec::new();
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
                let suffix = name
                    .strip_prefix("refs/apk2/proposals/")
                    .ok_or_else(|| io::Error::other("invalid proposal ref"))?;
                let archive = format!("refs/apk2/merged/{suffix}");
                updates.push_str(&format!("option no-deref\nupdate {archive} {oid}\n"));
                archived.push(archive);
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
        Ok(SyncedRefs {
            deleted,
            archived,
            unmerged,
        })
    }
}
