//! Kernel uevent monitor for hidraw add/remove (raw netlink, no libudev).

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use tokio::io::unix::AsyncFd;

const NETLINK_KOBJECT_UEVENT: libc::c_int = 15;
const KERNEL_GROUP: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotplugEvent {
    pub action: Action,
    /// e.g. "hidraw3"
    pub devname: String,
}

pub struct Monitor {
    fd: AsyncFd<OwnedFd>,
}

impl Monitor {
    pub fn new() -> io::Result<Monitor> {
        // SAFETY: plain socket(2)/bind(2) calls with a zeroed, fully initialised sockaddr_nl.
        unsafe {
            let raw = libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                NETLINK_KOBJECT_UEVENT,
            );
            if raw < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(raw);
            let mut addr: libc::sockaddr_nl = std::mem::zeroed();
            addr.nl_family = libc::AF_NETLINK as u16;
            addr.nl_groups = KERNEL_GROUP;
            let r = libc::bind(
                raw,
                &addr as *const _ as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_nl>() as u32,
            );
            if r < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `OwnedFd` owns the open socket for the lifetime of the AsyncFd.
            let fd = AsyncFd::register(fd).map_err(|e| e.into_parts().1)?;
            Ok(Monitor { fd })
        }
    }

    /// Wait for the next hidraw add/remove event.
    pub async fn next(&self) -> io::Result<HotplugEvent> {
        let mut buf = [0u8; 8192];
        loop {
            let mut guard = self.fd.readable().await?;
            let res = guard.try_io(|fd| {
                // SAFETY: recvfrom into a valid buffer / zeroed sockaddr_nl of the stated size.
                unsafe {
                    let mut from: libc::sockaddr_nl = std::mem::zeroed();
                    let mut len = std::mem::size_of::<libc::sockaddr_nl>() as u32;
                    let n = libc::recvfrom(
                        fd.as_raw_fd(),
                        buf.as_mut_ptr().cast(),
                        buf.len(),
                        0,
                        &mut from as *mut _ as *mut libc::sockaddr,
                        &mut len,
                    );
                    if n < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    // Only trust messages that come from the kernel (pid 0).
                    Ok((n as usize, from.nl_pid))
                }
            });
            match res {
                Ok(Ok((n, pid))) => {
                    if pid == 0 {
                        if let Some(ev) = parse(&buf[..n]) {
                            return Ok(ev);
                        }
                    }
                }
                Ok(Err(e)) => return Err(e),
                Err(_would_block) => continue,
            }
        }
    }
}

fn parse(msg: &[u8]) -> Option<HotplugEvent> {
    let mut action = None;
    let mut subsystem = None;
    let mut devname = None;
    for part in msg.split(|&b| b == 0) {
        let s = std::str::from_utf8(part).ok()?;
        if let Some(v) = s.strip_prefix("ACTION=") {
            action = Some(v);
        } else if let Some(v) = s.strip_prefix("SUBSYSTEM=") {
            subsystem = Some(v);
        } else if let Some(v) = s.strip_prefix("DEVNAME=") {
            devname = Some(v);
        }
    }
    if subsystem? != "hidraw" {
        return None;
    }
    let action = match action? {
        "add" => Action::Add,
        "remove" => Action::Remove,
        _ => return None,
    };
    Some(HotplugEvent {
        action,
        devname: devname?.rsplit('/').next()?.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hidraw_add() {
        let m = b"add@/devices/x/hidraw/hidraw3\0ACTION=add\0DEVPATH=/devices/x\0SUBSYSTEM=hidraw\0DEVNAME=hidraw3\0MAJOR=241\0";
        assert_eq!(
            parse(m),
            Some(HotplugEvent {
                action: Action::Add,
                devname: "hidraw3".into()
            })
        );
    }

    #[test]
    fn ignores_other_subsystems() {
        let m = b"add@/x\0ACTION=add\0SUBSYSTEM=usb\0DEVNAME=bus/usb/001/002\0";
        assert_eq!(parse(m), None);
    }
}
