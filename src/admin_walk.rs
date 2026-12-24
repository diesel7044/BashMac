//! Descriptor-relative direct search (macOS only).
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString, OsStr},
    fs::File,
    io::{self, BufRead, BufReader},
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
};

const NONBLOCK: c_int = 0x4;
const NOFOLLOW: c_int = 0x100;
const DIRECTORY: c_int = 0x100000;
const CLOEXEC: c_int = 0x1000000;
const NOFOLLOW_ANY: c_int = 0x20000000;
const BASE: c_int = NONBLOCK | NOFOLLOW | CLOEXEC;

#[repr(C)]
struct Dirent {
    inode: u64,
    seek: u64,
    reclen: u16,
    namlen: u16,
    kind: u8,
    name: [u8; 1024],
}
extern "C" {
    fn openat(fd: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
    fn fdopendir(fd: c_int) -> *mut c_void;
    fn readdir(dir: *mut c_void) -> *const Dirent;
    fn closedir(dir: *mut c_void) -> c_int;
    fn __error() -> *mut c_int;
}
struct Dir(*mut c_void);
impl Drop for Dir {
    fn drop(&mut self) {
        unsafe { closedir(self.0) };
    }
}

fn open_entry(parent: c_int, name: &CStr, flags: c_int) -> io::Result<File> {
    let fd = unsafe { openat(parent, name.as_ptr(), flags) };
    if fd == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn scan(
    folder: File,
    relative: &Path,
    device: u64,
    pattern: &[u8],
    depth: usize,
    hits: &mut Vec<PathBuf>,
    budget: &mut usize,
) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other("direct search exceeded its depth limit"));
    }
    let iterator_fd = folder.try_clone()?.into_raw_fd();
    let ptr = unsafe { fdopendir(iterator_fd) };
    if ptr.is_null() {
        let error = io::Error::last_os_error();
        drop(unsafe { File::from_raw_fd(iterator_fd) });
        return Err(error);
    }
    let dir = Dir(ptr);
    loop {
        unsafe { *__error() = 0 };
        let ptr = unsafe { readdir(dir.0) };
        if ptr.is_null() {
            return if unsafe { *__error() } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            };
        }
        // Darwin readdir returns a variable-sized record, not a Rust Dirent.
        let (inode, kind, namlen, reclen) = unsafe {
            (
                std::ptr::addr_of!((*ptr).inode).read_unaligned(),
                std::ptr::addr_of!((*ptr).kind).read_unaligned(),
                std::ptr::addr_of!((*ptr).namlen).read_unaligned(),
                std::ptr::addr_of!((*ptr).reclen).read_unaligned(),
            )
        };
        let start = std::mem::offset_of!(Dirent, name);
        let len = usize::from(namlen);
        if len >= 1024 || usize::from(reclen) <= start + len {
            return Err(io::Error::other("invalid Darwin directory record"));
        }
        let name = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>().add(start), len) };
        if name.is_empty() || name == b"." || name == b".." || name.contains(&b'/') {
            continue;
        }
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("entry budget exhausted"))?;
        let flag = match kind {
            4 => DIRECTORY,
            // O_EVTONLY obtains a descriptor for metadata without requesting file data.
            8 => 0x8000,
            _ => continue,
        };
        let c_name = CString::new(name)?;
        let opened = open_entry(folder.as_raw_fd(), &c_name, BASE | flag)?;
        let meta = opened.metadata()?;
        if meta.dev() != device || meta.ino() != inode {
            continue;
        }
        let relative = relative.join(OsStr::from_bytes(name));
        if flag == DIRECTORY && meta.is_dir() {
            scan(opened, &relative, device, pattern, depth + 1, hits, budget)?;
        } else if meta.is_file() && meta.nlink() == 1 {
            // A fixed-size buffer and overlap give literal byte matching even
            // across read boundaries without collecting a complete file.
            if meta.len() > 1024 * 1024 {
                continue;
            }
            let readable = open_entry(folder.as_raw_fd(), &c_name, BASE)?;
            let current = readable.metadata()?;
            if !current.is_file()
                || current.dev() != device
                || current.ino() != meta.ino()
                || current.nlink() != 1
                || current.len() > 1024 * 1024
            {
                continue;
            }
            use std::io::Read;
            let mut reader = BufReader::new(readable.take(1024 * 1024));
            let mut tail = Vec::new();
            loop {
                let chunk = reader.fill_buf()?;
                if chunk.is_empty() {
                    break;
                }
                tail.extend_from_slice(chunk);
                if tail.windows(pattern.len()).any(|part| part == pattern) {
                    hits.push(relative);
                    break;
                }
                let advance = chunk.len();
                let drop = tail.len().saturating_sub(pattern.len() - 1);
                tail.drain(..drop);
                reader.consume(advance);
            }
        }
    }
}

pub(super) fn bind(scope: &Path) -> io::Result<File> {
    if !scope.is_absolute() {
        return Err(io::Error::other("expected absolute scope"));
    }
    let scope = CString::new(scope.as_os_str().as_bytes())?;
    open_entry(-2, &scope, NONBLOCK | CLOEXEC | DIRECTORY | NOFOLLOW_ANY)
}

pub(super) fn search_bound(root: File, pattern: &[u8]) -> io::Result<Vec<PathBuf>> {
    if pattern.is_empty() {
        return Err(io::Error::other("expected a nonempty literal"));
    }
    let dev = root.metadata()?.dev();
    let mut hits = Vec::new();
    scan(root, Path::new(""), dev, pattern, 0, &mut hits, &mut 256)?;
    hits.sort_unstable();
    Ok(hits)
}

#[cfg(test)]
pub(super) fn search(scope: &Path, pattern: &[u8]) -> io::Result<Vec<PathBuf>> {
    search_bound(bind(scope)?, pattern)
}
