use super::super::protocol::{is_valid, Clip, Item, MAX_CLIP, TEXT};
use ashpd::desktop::clipboard::Clipboard;
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::time::{Duration, Instant};

/// Reads what the portal offers of the `wanted` kinds, as much as fits in [`MAX_CLIP`]. A kind
/// that is too large or isn't what it says is left out.
pub(super) async fn read_selection(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    wanted: &[&str],
) -> Clip {
    let mut clip = Clip::default();
    for mime in wanted {
        let kind = if *mime == "text/plain" { TEXT } else { mime };
        let room = MAX_CLIP - clip.size();
        let fd = match clipboard.selection_read(session, mime).await {
            Ok(fd) => fd,
            Err(e) => {
                tracing::info!("The portal wouldn't give the clipboard as {mime}: {e}");
                continue;
            }
        };
        let data = tokio::task::spawn_blocking(move || read_limited(fd.into(), room)).await;
        match data {
            Ok(Ok(Some(data))) if is_valid(kind, &data) => {
                if !clip.items.iter().any(|i| i.mime == kind) {
                    clip.items.push(Item {
                        mime: kind.to_string(),
                        data,
                    });
                }
            }
            Ok(Ok(Some(data))) => {
                tracing::info!("The clipboard as {mime} isn't valid ({} bytes)", data.len());
            }
            Ok(Ok(None)) => tracing::info!("The clipboard as {mime} is too large"),
            Ok(Err(e)) => tracing::info!("Couldn't read the clipboard as {mime}: {e}"),
            Err(e) => tracing::info!("Couldn't read the clipboard as {mime}: {e}"),
        }
    }
    clip
}

/// How long the program that owns the clipboard has to start and finish writing it.
pub(super) const SOURCE_PATIENCE: Duration = Duration::from_secs(5);

/// Reads all of `fd` if it is at most `limit` bytes.
///
/// The portal hands out a pipe that does not block, and the program that owns the clipboard (a
/// browser, say, with an image) may not have written anything yet when it is first read: that is
/// an empty pipe, not the end of the data. So an empty pipe is waited on, up to
/// [`SOURCE_PATIENCE`] in all.
pub(super) fn read_limited(fd: OwnedFd, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let deadline = Instant::now() + SOURCE_PATIENCE;
    let mut file = std::fs::File::from(fd);
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&chunk[..n]);
                if bytes.len() > limit {
                    return Ok(None);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                wait_until_readable(&file, left);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Some(bytes))
}

/// Blocks until `file` has something to read or has been closed, or `at_most` has passed.
pub(super) fn wait_until_readable(file: &std::fs::File, at_most: Duration) {
    let mut watched = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = at_most.as_millis().min(i32::MAX as u128) as libc::c_int;
    // Whatever poll says, the next read tells what happened; an interrupted wait just repeats.
    // SAFETY: `watched` is one valid `pollfd` and the count passed is 1.
    unsafe { libc::poll(&mut watched, 1, millis) };
}

/// Writes `data` to whoever is pasting. Whether it all went is the answer.
pub(super) async fn deliver(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    serial: u32,
    data: Vec<u8>,
) -> bool {
    let Ok(fd) = clipboard.selection_write(session, serial).await else {
        return false;
    };
    tokio::task::spawn_blocking(move || {
        std::fs::File::from(OwnedFd::from(fd))
            .write_all(&data)
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::FromRawFd;
    use std::thread;

    #[test]
    fn a_source_that_is_slow_to_write_is_waited_for() {
        let mut ends = [0; 2];
        // SAFETY: `ends` has room for the two descriptors `pipe2` returns.
        assert_eq!(
            unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK) },
            0
        );
        // SAFETY: both descriptors are new and owned by nothing else.
        let (reader, writer) =
            unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        let source = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            let mut writer = std::fs::File::from(writer);
            writer.write_all(b"the image").unwrap();
        });
        assert_eq!(
            read_limited(reader, 1024).unwrap(),
            Some(b"the image".to_vec())
        );
        source.join().unwrap();
    }

    #[test]
    fn data_over_the_limit_is_not_returned() {
        let mut ends = [0; 2];
        // SAFETY: as above.
        assert_eq!(
            unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK) },
            0
        );
        // SAFETY: as above.
        let (reader, writer) =
            unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        std::fs::File::from(writer).write_all(&[1u8; 100]).unwrap();
        assert_eq!(read_limited(reader, 10).unwrap(), None);
    }
}
