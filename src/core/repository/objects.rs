use std::ffi::OsString;
use std::io;
use std::path::Path;

use super::{object_id, split_entry, Git};

impl<'a> Git<'a> {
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
        self.note_bytes_at(commit, path)?
            .map(String::from_utf8)
            .transpose()
            .map_err(io::Error::other)
    }

    pub fn note_bytes_at(&self, commit: &str, path: &Path) -> io::Result<Option<Vec<u8>>> {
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
        Ok(Some(contents))
    }
}
