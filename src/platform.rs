//! Native Darwin I/O policy and CoreFoundation volume capacities.
//! Only the important-use capacity is eligible as 'available including purgeable'.
#[cfg(target_os = "macos")]
extern "C" {
    fn setiopolicy_np(iotype: i32, scope: i32, policy: i32) -> i32;
}

/// sys/resource.h on macOS
#[cfg(target_os = "macos")]
const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: i32 = 3;
#[cfg(target_os = "macos")]
const IOPOL_SCOPE_PROCESS: i32 = 0;
#[cfg(target_os = "macos")]
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: i32 = 1;

/// Restrict only the dedicated preflight thread, not the host application.
pub fn thread_materialize_off() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            1,
            IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
        ) == 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// stat st_flags bit for a file whose data lives only in iCloud
pub const SF_DATALESS: u32 = 0x4000_0000;

/// Make this process (and, if macOS keeps the policy across fork and exec,
/// its children) fail with EDEADLK instead of downloading a dataless iCloud
/// file. Returns true if the kernel accepted the policy.
pub fn materialize_off() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_PROCESS,
            IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
        ) == 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
/// Allow this process to materialize cloud-only items, the ordinary macOS behaviour:
/// for the Trash, and for commands run while BashMac is off.
pub fn materialize_on() -> bool {
    #[cfg(target_os = "macos")]
    {
        const IOPOL_MATERIALIZE_DATALESS_FILES_ON: i32 = 2;
        unsafe {
            setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                IOPOL_SCOPE_PROCESS,
                IOPOL_MATERIALIZE_DATALESS_FILES_ON,
            ) == 0
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Interpret only the documented flag; tests can exercise a synthetic cloud-only entry without
/// creating or touching a real iCloud placeholder.
fn dataless(flags: u32) -> bool {
    flags & SF_DATALESS != 0
}
pub fn process_io_policy() -> Option<i32> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn getiopolicy_np(t: i32, s: i32) -> i32;
        }
        let v = unsafe {
            getiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                IOPOL_SCOPE_PROCESS,
            )
        };
        (v >= 0).then_some(v)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
/// True if the path is an iCloud file or folder whose content is not on
/// this disk. lstat does not download anything.
pub fn is_dataless(path: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        std::fs::symlink_metadata(path)
            .map(|m| dataless(m.st_flags()))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

#[cfg(target_os = "macos")]
mod cf {
    use std::ffi::c_void;
    pub type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub static kCFURLVolumeAvailableCapacityForImportantUsageKey: Ref;
        pub static kCFURLVolumeTotalCapacityKey: Ref;
        pub fn CFURLCreateFromFileSystemRepresentation(
            alloc: Ref,
            buf: *const u8,
            len: isize,
            is_dir: u8,
        ) -> Ref;
        pub fn CFURLCopyResourcePropertyForKey(
            url: Ref,
            key: Ref,
            value: *mut Ref,
            error: *mut Ref,
        ) -> u8;
        pub fn CFNumberGetValue(num: Ref, kind: isize, out: *mut c_void) -> u8;
        pub fn CFRelease(r: Ref);
    }
    /// CFNumberType kCFNumberSInt64Type
    pub const SINT64: isize = 4;

    pub unsafe fn number(url: Ref, key: Ref) -> Option<i64> {
        let mut v: Ref = std::ptr::null();
        if CFURLCopyResourcePropertyForKey(url, key, &mut v, std::ptr::null_mut()) == 0
            || v.is_null()
        {
            return None;
        }
        let mut n: i64 = 0;
        let ok = CFNumberGetValue(v, SINT64, &mut n as *mut i64 as *mut c_void) != 0;
        CFRelease(v);
        if ok {
            Some(n)
        } else {
            None
        }
    }
}

/// Zero from the important-use key is valid; missing data is unknown.
fn important_space(important: Option<i64>, total: Option<i64>) -> Option<(u64, u64)> {
    Some((
        important.filter(|n| *n >= 0)? as u64,
        total.filter(|n| *n > 0)? as u64,
    ))
}

/// The volume holding `path`: (available space including purgeable, as
/// Finder and Storage show it; total size) in bytes. Asked straight from
/// macOS (CoreFoundation), so no osascript and nothing downloaded.
pub fn volume_space(path: &str) -> Option<(u64, u64)> {
    #[cfg(target_os = "macos")]
    unsafe {
        let b = path.as_bytes();
        let url = cf::CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            b.as_ptr(),
            b.len() as isize,
            1,
        );
        if url.is_null() {
            return None;
        }
        let important = cf::number(url, cf::kCFURLVolumeAvailableCapacityForImportantUsageKey);
        let total = cf::number(url, cf::kCFURLVolumeTotalCapacityKey);
        cf::CFRelease(url);
        important_space(important, total)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthetic_dataless_flag_is_not_a_permission_or_visibility_bit() {
        assert!(super::dataless(0x4000_0000));
        assert!(super::dataless(0x4000_8000));
        assert!(!super::dataless(0x0000_8000));
        assert!(!super::dataless(0));
    }
    #[test]
    fn missing_purgeable_aware_read_is_unknown_and_zero_is_valid() {
        assert_eq!(super::important_space(None, Some(1000)), None);
        assert_eq!(super::important_space(Some(-1), Some(1000)), None);
        assert_eq!(super::important_space(Some(0), Some(1000)), Some((0, 1000)));
        assert_eq!(
            super::important_space(Some(740), Some(1000)),
            Some((740, 1000))
        );
    }
}

/// Exact argument array of a process of the same user (KERN_PROCARGS2).
/// bash hides its own arguments and options while it reads BASH_ENV.
#[cfg(target_os = "macos")]
pub fn process_args(pid: i32) -> Option<Vec<Vec<u8>>> {
    extern "C" {
        fn sysctl(
            name: *mut i32,
            namelen: u32,
            old: *mut u8,
            oldlen: *mut usize,
            new: *mut u8,
            newlen: usize,
        ) -> i32;
    }
    const CTL_KERN: i32 = 1;
    const KERN_PROCARGS2: i32 = 49;
    let mut mib = [CTL_KERN, KERN_PROCARGS2, pid];
    // ARG_MAX on macOS is 1 MiB; the reply also holds the count and the path.
    let mut buf = vec![0u8; (1 << 20) + 4096];
    let mut len = buf.len();
    let rc = unsafe {
        sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len < 4 {
        return None;
    }
    parse_process_args(&buf[..len])
}
#[cfg(not(target_os = "macos"))]
pub fn process_args(_: i32) -> Option<Vec<Vec<u8>>> {
    None
}
fn parse_process_args(b: &[u8]) -> Option<Vec<Vec<u8>>> {
    let count = usize::try_from(i32::from_ne_bytes(b.get(..4)?.try_into().ok()?)).ok()?;
    let mut rest = &b[4..];
    rest = &rest[rest.iter().position(|c| *c == 0)?..];
    rest = &rest[rest.iter().position(|c| *c != 0)?..];
    let mut out = Vec::new();
    for _ in 0..count {
        let end = rest.iter().position(|c| *c == 0)?;
        out.push(rest[..end].to_vec());
        rest = &rest[end + 1..];
    }
    Some(out)
}
#[cfg(test)]
mod args_tests {
    use super::*;
    #[test]
    fn argument_array_is_read_exactly_or_not_at_all() {
        let mut b = 3i32.to_ne_bytes().to_vec();
        b.extend(b"/bin/bash\0\0\0\0bash\0\0two words\0ENV=1\0");
        assert_eq!(
            parse_process_args(&b).unwrap(),
            [b"bash".to_vec(), b"".to_vec(), b"two words".to_vec()]
        );
        assert!(parse_process_args(&b[..20]).is_none());
        assert!(parse_process_args(b"").is_none());
    }
}
