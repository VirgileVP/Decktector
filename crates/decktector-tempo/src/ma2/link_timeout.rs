//! How long the OS lets sent data go unacknowledged before it gives the
//! connection up. Left alone, that takes minutes.
//!
//! The systems check it when they retransmit, so the connection ends at the
//! first retransmission past the timeout rather than right on it.

use std::io;
use std::time::Duration;

use tokio::net::TcpStream;

#[cfg(target_os = "linux")]
pub(super) fn set(stream: &TcpStream, timeout: Duration) -> io::Result<()> {
    socket2::SockRef::from(stream).set_tcp_user_timeout(Some(timeout))
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn set(stream: &TcpStream, timeout: Duration) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    use {
        libc::{c_int, setsockopt, socklen_t, IPPROTO_TCP},
        std::os::fd::AsRawFd,
        TCP_RXT_CONNDROPTIME as OPTION,
    };
    #[cfg(windows)]
    use {
        std::os::windows::io::AsRawSocket,
        windows_sys::Win32::Networking::WinSock::{
            setsockopt, IPPROTO_TCP, SOCKET, TCP_MAXRT as OPTION,
        },
    };

    #[cfg(target_os = "macos")]
    let (socket, length) = (stream.as_raw_fd(), size_of::<c_int>() as socklen_t);
    #[cfg(windows)]
    let (socket, length) = (stream.as_raw_socket() as SOCKET, size_of::<i32>() as i32);

    // Both options are a 32-bit count of seconds, where 0 means the default.
    let seconds = i32::try_from(timeout.as_secs()).unwrap_or(i32::MAX).max(1);
    // SAFETY: the socket is open for as long as `stream` is borrowed, and the
    // value points to a live `i32` of the length given, which is only read.
    let result = unsafe {
        setsockopt(
            socket,
            IPPROTO_TCP,
            OPTION,
            (&raw const seconds).cast(),
            length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(super) fn set(_stream: &TcpStream, _timeout: Duration) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Reads the timeout back from the socket.
#[cfg(all(test, target_os = "linux"))]
pub(super) fn get(stream: &TcpStream) -> io::Result<Duration> {
    let timeout = socket2::SockRef::from(stream).tcp_user_timeout()?;
    Ok(timeout.unwrap_or_default())
}

/// Reads the timeout back from the socket.
#[cfg(all(test, target_os = "macos"))]
pub(super) fn get(stream: &TcpStream) -> io::Result<Duration> {
    use std::os::fd::AsRawFd;

    let mut seconds: libc::c_int = 0;
    let mut length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: the descriptor is open for as long as `stream` is borrowed, and
    // `seconds` and `length` are live, `length` being the size of `seconds`.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::IPPROTO_TCP,
            TCP_RXT_CONNDROPTIME,
            (&raw mut seconds).cast(),
            &mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Duration::from_secs(seconds as u64))
}

/// From macOS's `<netinet/tcp.h>`; the `libc` crate does not have it.
#[cfg(target_os = "macos")]
const TCP_RXT_CONNDROPTIME: libc::c_int = 0x80;
