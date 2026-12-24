//! Changes of the files that the widget shows.

use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

use rustix::fs::inotify;

/// Reports when a file in a directory has been replaced.
pub struct Watch(OwnedFd, &'static [u8]);

impl Watch {
    pub fn new(directory: &Path, name: &'static [u8]) -> std::io::Result<Self> {
        std::fs::create_dir_all(directory)?;
        let fd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        inotify::add_watch(&fd, directory, inotify::WatchFlags::MOVED_TO | inotify::WatchFlags::CLOSE_WRITE)?;
        Ok(Self(fd, name))
    }

    pub fn take_change(&self) -> bool {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.0, &mut buffer);
        let mut is_changed = false;
        while let Ok(event) = reader.next() {
            is_changed |= event.file_name().is_some_and(|name| name.to_bytes() == self.1);
        }
        is_changed
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
