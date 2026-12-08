use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use super::{nul_entries, object_id, Git};
use crate::core::blob_batch::BlobBatch;

impl<'a> Git<'a> {
    pub fn create_commit(&self, tree: &str, parent: &str, message: &str) -> io::Result<String> {
        let output = self.output(
            self.command()
                .args(["commit-tree", tree, "-p", parent, "-m", message]),
            "commit-tree",
        )?;
        object_id(&output)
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
