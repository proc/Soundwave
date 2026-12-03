//! One running Soundwave per user on Windows and Linux.
//!
//! There, a double-clicked file starts a new process with the file as an argument (`%1` / `%F`).
//! [`claim`] first tries to hand those paths to an already-running instance; if one answers, the
//! new process exits. Otherwise it becomes that instance: a background thread listens for later
//! launches, queues their paths here and wakes the UI, which picks them up with [`take`].
//!
//! - Linux/Unix: a Unix domain socket, `$XDG_RUNTIME_DIR/soundwave.sock` (that directory is
//!   private to the user), falling back to the config dir with the socket set to mode 0600.
//! - Windows: a localhost TCP port. The port and a random token are written to
//!   `%APPDATA%\soundwave\instance`; a client must send the token first, so other local
//!   processes that can't read the user's profile can't inject paths.
//!
//! Wire format (one message per connection): `[token]`, then a little-endian `u32` path count,
//! then per path a `u32` byte length and the path's raw bytes (UTF-16LE on Windows). The receiver
//! answers with one ack byte, so a stale endpoint is never mistaken for a live instance.
//!
//! macOS doesn't need any of this: Finder sends Apple Events to the running app (see
//! `macos_open`).

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const ACK: u8 = b'K';
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PATHS: usize = 10_000;
const MAX_PATH_BYTES: usize = 64 * 1024;

/// A launch message received from another process. `None` means nothing arrived since the last
/// [`take`]; `Some(vec![])` means a launch without files (bring the window forward).
static PENDING: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Outcome of [`claim`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// This process is the running instance (or single-instance mode couldn't be set up).
    Primary,
    /// The paths were handed to the running instance; this process should exit.
    Forwarded,
}

/// Forwards `paths` to a running instance, or becomes the running instance.
///
/// Call early in `main`, with absolute paths (the other instance has its own working directory).
pub fn claim(paths: &[PathBuf]) -> Claim {
    match default_dir() {
        Some(dir) => claim_in(&dir, paths),
        None => Claim::Primary,
    }
}

/// [`claim`] with the endpoint kept in `dir` instead of the per-user default (used by tests).
pub fn claim_in(dir: &Path, paths: &[PathBuf]) -> Claim {
    match imp::claim(dir, paths) {
        Ok(claim) => claim,
        Err(e) => {
            eprintln!("soundwave: single-instance setup failed, continuing standalone: {e}");
            Claim::Primary
        }
    }
}

/// Sets how to wake the UI when another launch sends files (called once the egui context exists).
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(f));
}

/// What other launches sent since the last call: `None` if nothing, otherwise their files
/// (possibly empty, which still means "bring the window forward").
pub fn take() -> Option<Vec<PathBuf>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn deliver(paths: Vec<PathBuf>) {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Vec::new).extend(paths);
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

#[cfg(unix)]
fn default_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute() && d.is_dir())
        .or_else(|| Some(dirs::config_dir()?.join("soundwave")))
}

#[cfg(windows)]
fn default_dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soundwave"))
}

// ---- wire format -----------------------------------------------------------------------------

#[cfg(unix)]
fn path_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}

#[cfg(unix)]
fn path_from_bytes(b: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(OsString::from_vec(b)))
}

#[cfg(windows)]
fn path_bytes(p: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect()
}

#[cfg(windows)]
fn path_from_bytes(b: Vec<u8>) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    if b.len() % 2 != 0 {
        return None;
    }
    let wide: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(PathBuf::from(OsString::from_wide(&wide)))
}

fn encode(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(paths.len() as u32).to_le_bytes());
    for p in paths {
        let b = path_bytes(p);
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(&b);
    }
    out
}

fn read_u32(r: &mut impl Read) -> io::Result<usize> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b) as usize)
}

fn decode(r: &mut impl Read) -> io::Result<Vec<PathBuf>> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_owned());
    let count = read_u32(r)?;
    if count > MAX_PATHS {
        return Err(bad("too many paths"));
    }
    let mut paths = Vec::with_capacity(count);
    for _ in 0..count {
        let len = read_u32(r)?;
        if len > MAX_PATH_BYTES {
            return Err(bad("path too long"));
        }
        let mut b = vec![0u8; len];
        r.read_exact(&mut b)?;
        paths.push(path_from_bytes(b).ok_or_else(|| bad("malformed path"))?);
    }
    Ok(paths)
}

/// Client side: sends the message and waits for the ack.
fn send(mut stream: impl Read + Write, prefix: &[u8], paths: &[PathBuf]) -> io::Result<()> {
    let mut msg = prefix.to_vec();
    msg.extend(encode(paths));
    stream.write_all(&msg)?;
    stream.flush()?;
    let mut ack = [0u8; 1];
    stream.read_exact(&mut ack)?;
    if ack[0] == ACK { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidData, "bad ack")) }
}

/// Server side: reads one message, queues the paths and acks it.
fn receive(mut stream: impl Read + Write, token: &[u8]) -> io::Result<()> {
    if !token.is_empty() {
        let mut got = vec![0u8; token.len()];
        stream.read_exact(&mut got)?;
        if got != token {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "wrong token"));
        }
    }
    let paths = decode(&mut stream)?;
    // Queue before acking, so once the sender sees the ack (and exits) the paths are already
    // waiting for `take`.
    deliver(paths);
    stream.write_all(&[ACK])
}

// ---- Unix: domain socket ---------------------------------------------------------------------

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn try_forward(sock: &Path, paths: &[PathBuf]) -> io::Result<()> {
        let stream = UnixStream::connect(sock)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        send(stream, &[], paths)
    }

    pub(super) fn claim(dir: &Path, paths: &[PathBuf]) -> io::Result<Claim> {
        let sock = dir.join("soundwave.sock");
        if try_forward(&sock, paths).is_ok() {
            return Ok(Claim::Forwarded);
        }
        std::fs::create_dir_all(dir)?;
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                // Either a stale socket from a crashed instance, or another instance that started
                // a moment ago. Try it once more before treating it as stale.
                std::thread::sleep(Duration::from_millis(100));
                if try_forward(&sock, paths).is_ok() {
                    return Ok(Claim::Forwarded);
                }
                std::fs::remove_file(&sock)?;
                UnixListener::bind(&sock)?
            }
            Err(e) => return Err(e),
        };
        std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new().name("single-instance".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                if let Err(e) = receive(stream, &[]) {
                    eprintln!("soundwave: ignored message from another launch: {e}");
                }
            }
        })?;
        Ok(Claim::Primary)
    }
}

// ---- Windows: localhost TCP + token ----------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};

    const TOKEN_LEN: usize = 32;

    /// Reads `<port> <token>` from the endpoint file.
    fn read_endpoint(file: &Path) -> Option<(u16, Vec<u8>)> {
        let s = std::fs::read_to_string(file).ok()?;
        let (port, token) = s.trim().split_once(' ')?;
        let port = port.parse().ok()?;
        (token.len() == TOKEN_LEN).then(|| (port, token.as_bytes().to_vec()))
    }

    fn try_forward(file: &Path, paths: &[PathBuf]) -> io::Result<()> {
        let (port, token) =
            read_endpoint(file).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no endpoint"))?;
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        send(stream, &token, paths)
    }

    pub(super) fn claim(dir: &Path, paths: &[PathBuf]) -> io::Result<Claim> {
        let file = dir.join("instance");
        if try_forward(&file, paths).is_ok() {
            return Ok(Claim::Forwarded);
        }
        std::fs::create_dir_all(dir)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let token = format!("{:032x}", rand::random::<u128>()).into_bytes();
        let tmp = dir.join("instance.tmp");
        std::fs::write(&tmp, format!("{port} {}", String::from_utf8_lossy(&token)))?;
        std::fs::rename(&tmp, &file)?;
        std::thread::Builder::new().name("single-instance".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                if let Err(e) = receive(stream, &token) {
                    eprintln!("soundwave: ignored message from another launch: {e}");
                }
            }
        })?;
        Ok(Claim::Primary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_encoding() {
        let paths = vec![PathBuf::from("/music/a b.flac"), PathBuf::from("/x/ünïcødé\nline.mp3"), PathBuf::new()];
        let bytes = encode(&paths);
        assert_eq!(decode(&mut bytes.as_slice()).unwrap(), paths);
    }

    #[test]
    fn rejects_oversized() {
        let bytes = (MAX_PATHS as u32 + 1).to_le_bytes();
        assert!(decode(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn second_claim_forwards_to_first() {
        let dir = std::env::temp_dir().join(format!("soundwave-si-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(claim_in(&dir, &[]), Claim::Primary);
        let sent = vec![PathBuf::from("/tmp/one.mp3"), PathBuf::from("/tmp/two.flac")];
        assert_eq!(claim_in(&dir, &sent), Claim::Forwarded);
        assert_eq!(take(), Some(sent));
        assert_eq!(claim_in(&dir, &[]), Claim::Forwarded);
        assert_eq!(take(), Some(vec![]));
        assert_eq!(take(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
