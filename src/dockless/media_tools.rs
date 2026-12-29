//! Bounded local media tools. Keep video frames and OCR results off disk.
//! The caller runs on a worker thread, never on the UI or USB reader thread.
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) fn run(
    cmd: &mut Command,
    input: Option<Vec<u8>>,
    limit: usize,
    timeout: Duration,
) -> io::Result<Vec<u8>> {
    let mut child = cmd
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = child.stdout.take().expect("piped output");
    let stdin = child.stdin.take();
    // Drain output while sending input. Waiting first would deadlock when
    // one RGB frame or a long line list exceeds the kernel pipe capacity.
    thread::scope(|scope| {
        let reader = scope.spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            output.take(limit as u64 + 1).read_to_end(&mut bytes)?;
            if bytes.len() > limit {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Media output limit exceeded",
                ));
            }
            Ok(bytes)
        });
        let writer =
            input.map(|bytes| scope.spawn(move || stdin.expect("piped input").write_all(&bytes)));
        let start = Instant::now();
        let outcome = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(15)),
                Ok(None) => {
                    break Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Media tool timed out",
                    ));
                }
                Err(e) => break Err(e),
            }
        };
        if outcome.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let status = outcome?;
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Media reader stopped"))??;
        if !status.success() {
            return Err(io::Error::other("Media tool failed"));
        }
        if let Some(writer) = writer {
            writer
                .join()
                .map_err(|_| io::Error::other("Media writer stopped"))??;
        }
        Ok(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_multi_pipe_input_and_caps_output() {
        let bytes = vec![0x5a; 512 * 1024];
        let result = run(
            &mut Command::new("cat"),
            Some(bytes.clone()),
            bytes.len(),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(result, bytes);
        let oversized = run(
            &mut Command::new("cat"),
            Some(bytes),
            128,
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(oversized.kind(), io::ErrorKind::InvalidData);
    }
    #[test]
    fn times_out_and_reaps_the_process() {
        let problem = run(
            Command::new("sleep").arg("5"),
            None,
            1,
            Duration::from_millis(60),
        )
        .unwrap_err();
        assert_eq!(problem.kind(), io::ErrorKind::TimedOut);
    }
}
