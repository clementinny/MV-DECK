//! Shorten the pipe to a program. Linux keeps up to 64 KiB in one, which is
//! two thirds of a second of sound that cannot be taken back.
use std::ffi::c_int;
use std::os::fd::{AsRawFd, BorrowedFd};

extern "C" {
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

const F_SETPIPE_SZ: c_int = 1031;

/// Let at most `bytes` wait in the pipe; the system rounds up to a page of
/// memory. Returns the new size, or `None` if it stays as it was.
pub fn shorten(pipe: BorrowedFd<'_>, bytes: c_int) -> Option<usize> {
    // SAFETY: the descriptor is open while it is borrowed, and this command
    // takes one integer.
    let r = unsafe { fcntl(pipe.as_raw_fd(), F_SETPIPE_SZ, bytes) };
    usize::try_from(r).ok()
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd;

    #[test]
    fn a_pipe_gets_short_and_another_file_is_refused() {
        let (_r, w) = std::io::pipe().unwrap();
        let n = super::shorten(w.as_fd(), 4_096).unwrap();
        assert!((4_096..65_536).contains(&n), "{n}");
        let f = std::fs::File::open("/dev/null").unwrap();
        assert_eq!(super::shorten(f.as_fd(), 4_096), None);
    }
}
