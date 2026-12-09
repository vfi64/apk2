use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

use super::{nul_entries, object_id, split_entry, Git};

const PROPOSALS: &str = "refs/apk2/proposals/";
const TRANSFERS: &str = "refs/remotes/origin/apk2/";

pub struct ProposalRef {
    pub name: String,
    pub commit: String,
    pub transferred: Option<String>,
}

impl Git<'_> {
    /// Newest committer date first, then ascending ref name.
    pub fn archived_proposals(&self) -> io::Result<Vec<(String, String)>> {
        let listing = self.output(
            self.command().args([
                "for-each-ref",
                "--sort=refname",
                "--sort=-committerdate",
                "--format=%(refname:lstrip=3)%00%(objectname)",
                "refs/apk2/merged/",
            ]),
            "for-each-ref",
        )?;
        listing
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| {
                let (name, oid) = split_entry(line, 0)?;
                Ok((
                    std::str::from_utf8(name)
                        .map_err(io::Error::other)?
                        .to_owned(),
                    object_id(oid)?,
                ))
            })
            .collect()
    }

    pub fn proposal_refs(&self) -> io::Result<Vec<ProposalRef>> {
        let listing = self.output(
            self.command().args([
                "for-each-ref",
                "--sort=refname",
                "--format=%(refname)%00%(objectname)",
                PROPOSALS,
                TRANSFERS,
            ]),
            "for-each-ref",
        )?;
        let mut proposals = Vec::new();
        let mut transfers = BTreeMap::new();
        for line in listing
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
        {
            let (name, oid) = split_entry(line, 0)?;
            let name = std::str::from_utf8(name).map_err(io::Error::other)?;
            let oid = object_id(oid)?;
            if let Some(name) = name.strip_prefix(PROPOSALS) {
                proposals.push(ProposalRef {
                    name: name.to_owned(),
                    commit: oid,
                    transferred: None,
                });
            } else if let Some(name) = name.strip_prefix(TRANSFERS) {
                transfers.insert(name, oid);
            }
        }
        for proposal in &mut proposals {
            proposal.transferred = transfers.remove(proposal.name.as_str());
        }
        Ok(proposals)
    }

    pub fn proposal_worktree_differences(&self, commit: &str) -> io::Result<Vec<String>> {
        let base = object_id(&self.output(
            self.command().args(["merge-base", commit, "HEAD"]),
            "merge-base",
        )?)?;
        let paths = self.changed_paths(&base, commit)?;
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let tree = self.output(
            self.command()
                .args(["ls-tree", "-rz", "--full-tree", commit]),
            "ls-tree",
        )?;
        let mut blobs = BTreeMap::new();
        for entry in nul_entries(&tree) {
            let (metadata, path) = split_entry(entry, b'\t')?;
            blobs.insert(path, metadata);
        }
        // Batch reads for regular files. Symlinks and missing files take the mismatch path.
        let mut readable = Vec::new();
        let mut different = Vec::new();
        for path in &paths {
            let relative = path.as_os_str().as_bytes();
            let expected = blobs.get(relative);
            if path.components().any(|part| {
                !matches!(part, Component::Normal(name) if !name.as_bytes().eq_ignore_ascii_case(b".git"))
            }) {
                different.push(relative);
                continue;
            }
            let full = self.directory.join(path);
            match fs::symlink_metadata(&full) {
                Ok(metadata) if expected.is_none() && metadata.is_dir() => {}
                Ok(metadata) if metadata.is_file() => {
                    let oid = expected.and_then(|entry| {
                        entry
                            .strip_prefix(b"100644 blob ")
                            .or_else(|| entry.strip_prefix(b"100755 blob "))
                    });
                    if let Some(oid) = oid.filter(|_| {
                        full.parent().is_some_and(|parent| {
                            parent
                                .canonicalize()
                                .is_ok_and(|resolved| resolved == parent)
                        })
                    }) {
                        readable.push((relative, oid));
                    } else {
                        different.push(relative);
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    if expected.is_some() {
                        different.push(relative);
                    }
                }
                Ok(_) => different.push(relative),
                Err(error) => return Err(error),
            }
        }
        let files = readable.iter().map(|(path, _)| *path).collect::<Vec<_>>();
        let hashes = self.hash_worktree_files(&files)?;
        for ((path, expected), actual) in readable.into_iter().zip(hashes) {
            if actual.as_bytes() != expected {
                different.push(path);
            }
        }
        different.sort_unstable();
        Ok(different
            .into_iter()
            .map(|path| {
                Path::new(OsStr::from_bytes(path))
                    .to_string_lossy()
                    .escape_debug()
                    .to_string()
            })
            .collect())
    }
}
