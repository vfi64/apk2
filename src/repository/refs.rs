use std::io;

use super::{object_id, split_entry, Git};

impl<'a> Git<'a> {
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
}
