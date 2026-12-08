use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Stdio;

use super::{nul_entries, object_id, split_entry, Git};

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
    pub(super) fn checkout_status(&self, options: &[&str]) -> io::Result<Vec<u8>> {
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

    pub(super) fn ignored_paths(&self) -> io::Result<Vec<u8>> {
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

    pub(super) fn optional_head(&self, arguments: &[&str]) -> io::Result<Vec<u8>> {
        let output = self.command().args(arguments).output()?;
        if output.status.code() == Some(1) {
            return Ok(Vec::new());
        }
        Self::checked_output(output, arguments[0])
    }

    pub(super) fn hash_worktree_files(&self, paths: &[&[u8]]) -> io::Result<Vec<String>> {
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
}

fn metadata_fingerprint(metadata: &fs::Metadata) -> Vec<u8> {
    [
        metadata.size().to_be_bytes(),
        metadata.mtime().to_be_bytes(),
        metadata.mtime_nsec().to_be_bytes(),
    ]
    .concat()
}
