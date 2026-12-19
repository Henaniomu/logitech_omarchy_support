//! Async hidraw channel: request/response routing with timeouts, plus a
//! stream of unsolicited frames (notifications).

use hidpp::report::{Frame, Report};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use thiserror::Error;
use tokio::io::unix::AsyncFd;
use tokio::sync::{mpsc, oneshot};
use tracing::{trace, warn};

#[derive(Debug, Error)]
pub enum Error {
    #[error("timeout waiting for reply")]
    Timeout,
    #[error("channel closed")]
    Closed,
    #[error("device error (HID++ 2.0 code {0:#04x})")]
    Device20(u8),
    #[error("receiver error (HID++ 1.0 code {0:#04x})")]
    Device10(u8),
    #[error("feature not supported by this device")]
    Unsupported,
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

impl Error {
    /// Worth another attempt (device may be asleep / link busy).
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Timeout => true,
            Error::Io(e) => e.kind() == io::ErrorKind::BrokenPipe,
            // Receiver says the device is unreachable right now:
            // 0x04 = connect fail (off / out of range), 0x07 = busy.
            Error::Device10(code) => matches!(code, 0x04 | 0x07),
            // HID++ 2.0 ERR_BUSY: the device is momentarily occupied (e.g. just woke up).
            Error::Device20(code) => *code == 0x08,
            _ => false,
        }
    }
}

#[derive(Debug)]
pub enum Event {
    /// Unsolicited frame (notification, feature event).
    Frame(Frame),
    /// The hidraw node went away.
    Closed,
}

/// (device index, feature index / sub-id, sw_id)
type Key = (u8, u8, u8);

struct Inner {
    fd: AsyncFd<File>,
    pending: Mutex<HashMap<Key, oneshot::Sender<Frame>>>,
    closed: AtomicBool,
    next_sw: AtomicU8,
    write_lock: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct Channel {
    inner: Arc<Inner>,
}

impl Channel {
    /// Open a hidraw node and start its reader task. Must be called inside a
    /// tokio runtime.
    pub fn open(path: &Path) -> io::Result<(Channel, mpsc::UnboundedReceiver<Event>)> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)?;
        let inner = Arc::new(Inner {
            // SAFETY: `File` owns its descriptor, keeps it open and never changes it.
            fd: unsafe { AsyncFd::register(file) }.map_err(|e| e.into_parts().1)?,
            pending: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
            next_sw: AtomicU8::new(1),
            write_lock: tokio::sync::Mutex::new(()),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(reader(inner.clone(), tx));
        Ok((Channel { inner }, rx))
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::Relaxed)
    }

    fn alloc_sw(&self) -> u8 {
        // sw_id 0 is reserved for device-originated events; cycle 1..=15.
        loop {
            let v = self.inner.next_sw.fetch_add(1, Ordering::Relaxed);
            let sw = v % 15 + 1;
            if sw != 0 {
                return sw;
            }
        }
    }

    /// One request, one reply. No retry.
    pub async fn request(
        &self,
        index: u8,
        feature: u8,
        func: u8,
        params: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Error> {
        if self.is_closed() {
            return Err(Error::Closed);
        }
        let sw_id = self.alloc_sw();
        let key = (index, feature, sw_id);
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().unwrap().insert(key, tx);
        let _guard = PendingGuard {
            inner: &self.inner,
            key,
        };

        let bytes = Report {
            index,
            feature,
            func,
            sw_id,
            params: params.to_vec(),
        }
        .encode();
        self.write(&bytes).await?;

        match tokio::time::timeout(timeout, rx).await {
            Err(_) => Err(Error::Timeout),
            Ok(Err(_)) => Err(Error::Closed),
            Ok(Ok(Frame::Message { params, .. })) => Ok(params),
            Ok(Ok(Frame::Error20 { code, .. })) => Err(Error::Device20(code)),
            Ok(Ok(Frame::Error10 { code, .. })) => Err(Error::Device10(code)),
            Ok(Ok(other)) => {
                warn!(?other, "unexpected frame routed as reply");
                Err(Error::Closed)
            }
        }
    }

    /// Request with retries on transient failures (asleep devices).
    pub async fn request_retry(
        &self,
        index: u8,
        feature: u8,
        func: u8,
        params: &[u8],
        timeout: Duration,
        attempts: u32,
    ) -> Result<Vec<u8>, Error> {
        let mut last = Error::Timeout;
        for n in 0..attempts.max(1) {
            match self.request(index, feature, func, params, timeout).await {
                Ok(v) => return Ok(v),
                Err(e) if e.is_transient() => {
                    trace!(attempt = n, error = %e, "transient failure");
                    last = e;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    async fn write(&self, bytes: &[u8]) -> Result<(), Error> {
        let _w = self.inner.write_lock.lock().await;
        loop {
            let mut guard = self.inner.fd.writable().await?;
            match guard.try_io(|fd| fd.get_ref().write(bytes)) {
                Ok(Ok(_)) => return Ok(()),
                Ok(Err(e)) => return Err(Error::Io(e)),
                Err(_would_block) => continue,
            }
        }
    }
}

struct PendingGuard<'a> {
    inner: &'a Inner,
    key: Key,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.inner.pending.lock().unwrap().remove(&self.key);
    }
}

async fn reader(inner: Arc<Inner>, events: mpsc::UnboundedSender<Event>) {
    let mut buf = [0u8; 64];
    loop {
        let mut guard = match inner.fd.readable().await {
            Ok(g) => g,
            Err(_) => break,
        };
        match guard.try_io(|fd| fd.get_ref().read(&mut buf)) {
            Ok(Ok(0)) | Ok(Err(_)) => break,
            Ok(Ok(n)) => dispatch(&inner, &events, &buf[..n]),
            Err(_would_block) => continue,
        }
    }
    inner.closed.store(true, Ordering::Relaxed);
    inner.pending.lock().unwrap().clear(); // wakes waiters with Closed
    let _ = events.send(Event::Closed);
}

fn dispatch(inner: &Inner, events: &mpsc::UnboundedSender<Event>, data: &[u8]) {
    let Ok(frame) = Frame::decode(data) else {
        return;
    };
    let key = match &frame {
        Frame::Message {
            index,
            feature,
            sw_id,
            ..
        } if *sw_id != 0 => Some((*index, *feature, *sw_id)),
        Frame::Error20 {
            index,
            feature,
            sw_id,
            ..
        } => Some((*index, *feature, *sw_id)),
        Frame::Error10 {
            index,
            sub_id,
            address,
            ..
        } => Some((*index, *sub_id, address & 0x0F)),
        _ => None,
    };
    if let Some(key) = key {
        if let Some(tx) = inner.pending.lock().unwrap().remove(&key) {
            let _ = tx.send(frame);
            return;
        }
        // A reply to someone else's request (e.g. the kernel driver): ignore.
        trace!(?frame, "ignoring unmatched reply");
        return;
    }
    let _ = events.send(Event::Frame(frame));
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel")
            .field("closed", &self.is_closed())
            .finish()
    }
}
