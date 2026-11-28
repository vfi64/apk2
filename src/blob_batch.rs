use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct BlobBatch {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl BlobBatch {
    pub fn start(command: &mut Command) -> io::Result<Self> {
        let mut child = command
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        Ok(Self {
            child,
            input: Some(input),
            output: BufReader::new(output),
        })
    }

    pub fn copy_blob(&mut self, oid: &str, destination: &mut impl Write) -> io::Result<()> {
        let input = self.input.as_mut().expect("batch stdin is open");
        writeln!(input, "{oid}")?;
        // Git's header fits within 128 bytes even with a SHA-256 ID and a u64 size.
        let mut header = Vec::new();
        (&mut self.output)
            .take(128)
            .read_until(b'\n', &mut header)?;
        let size = header
            .strip_suffix(b"\n")
            .and_then(|line| line.strip_prefix(oid.as_bytes()))
            .and_then(|rest| rest.strip_prefix(b" blob "))
            .and_then(|size| std::str::from_utf8(size).ok())
            .and_then(|size| size.parse::<u64>().ok())
            .ok_or_else(|| {
                io::Error::other(format!("git cat-file: invalid blob header for {oid}"))
            })?;

        let copied = io::copy(&mut (&mut self.output).take(size), destination)?;
        if copied != size || self.output.fill_buf()?.is_empty() {
            return Err(io::Error::other(format!(
                "git cat-file: truncated blob {oid}"
            )));
        }
        if self.output.fill_buf()?[0] != b'\n' {
            return Err(io::Error::other(format!(
                "git cat-file: invalid blob separator for {oid}"
            )));
        }
        self.output.consume(1);
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        drop(self.input.take());
        if !self.output.fill_buf()?.is_empty() {
            return Err(io::Error::other("git cat-file: unexpected trailing output"));
        }
        let status = self.child.wait()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "git cat-file: batch exited with {status}"
            )));
        }
        Ok(())
    }
}

impl Drop for BlobBatch {
    fn drop(&mut self) {
        drop(self.input.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
