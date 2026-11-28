//! NTFS junctions (directory mount points): a directory that stands for another directory on a local volume. Unlike a
//! directory symlink, making one needs no privilege (a symlink needs Developer Mode or an elevated process), which is
//! why the mod content overlay links the base's folders with them on Windows (sunrise#7144).

use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FileAttributeTagInfo, GetDriveTypeW,
    GetFileInformationByHandleEx, MAXIMUM_REPARSE_DATA_BUFFER_SIZE,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;

/// Makes `at`, which must not exist, a junction to the directory `target`. A junction points at a local drive
/// (`C:\…`), never at a share. On an error `at` is left absent.
pub fn make(target: &Path, at: &Path) -> io::Result<()> {
    let target = local_path(target)?;
    // A junction on a share would be followed by the server, where the drive letter means nothing.
    local_path(at.parent().unwrap_or(at))?;
    let data = mount_point(&target)?;
    fs::create_dir(at)?;
    set_reparse_point(at, &data).inspect_err(|_| {
        let _ = fs::remove_dir(at);
    })
}

/// Whether `path` itself (not followed) is a junction.
pub fn is_junction(path: &Path) -> io::Result<bool> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = FILE_ATTRIBUTE_TAG_INFO {
        FileAttributes: 0,
        ReparseTag: 0,
    };
    // SAFETY: `file` is an open handle for this synchronous call, and `info` is a FILE_ATTRIBUTE_TAG_INFO of the size
    // passed.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && info.ReparseTag == IO_REPARSE_TAG_MOUNT_POINT)
}

/// `path` made absolute, as a drive path (`C:\…`, without a `\\?\` prefix), when its drive is not a share.
fn local_path(path: &Path) -> io::Result<Vec<u16>> {
    let path = std::path::absolute(path)?;
    let wide: Vec<u16> = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) => path.as_os_str().encode_wide().collect(),
            // `\\?\C:\…`: the same path without its four-unit prefix.
            Prefix::VerbatimDisk(_) => path.as_os_str().encode_wide().skip(4).collect(),
            _ => return Err(not_local()),
        },
        _ => return Err(not_local()),
    };
    // `C:\` and its nul.
    let root: Vec<u16> = wide[..2]
        .iter()
        .copied()
        .chain([u16::from(b'\\'), 0])
        .collect();
    // SAFETY: `root` is a nul-terminated drive root, read for this synchronous call.
    if unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOTE {
        return Err(not_local());
    }
    Ok(wide)
}

fn not_local() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a junction is made on a local drive and points at one",
    )
}

/// The REPARSE_DATA_BUFFER (`MountPointReparseBuffer`) of a junction to `print`, a local drive path: the NT name
/// (`\??\C:\…`) the I/O manager follows, then the name shown (`C:\…`), each nul-terminated, offsets and lengths in
/// bytes without the nuls.
fn mount_point(print: &[u16]) -> io::Result<Vec<u8>> {
    let substitute: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(print.iter().copied())
        .collect();
    let (substitute_bytes, print_bytes) = (substitute.len() * 2, print.len() * 2);
    // The four offset and length fields, then both names with their nuls.
    let data_len = 8 + substitute_bytes + 2 + print_bytes + 2;
    if 8 + data_len > MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the target's path is too long for a junction",
        ));
    }
    let mut data = Vec::with_capacity(8 + data_len);
    data.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    // ReparseDataLength, Reserved, SubstituteNameOffset, SubstituteNameLength, PrintNameOffset, PrintNameLength.
    for field in [
        data_len,
        0,
        0,
        substitute_bytes,
        substitute_bytes + 2,
        print_bytes,
    ] {
        data.extend((field as u16).to_le_bytes());
    }
    for unit in substitute.iter().chain(&[0u16]).chain(print).chain(&[0u16]) {
        data.extend(unit.to_le_bytes());
    }
    Ok(data)
}

fn set_reparse_point(at: &Path, data: &[u8]) -> io::Result<()> {
    let dir = fs::OpenOptions::new()
        .access_mode(GENERIC_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(at)?;
    let mut returned = 0u32;
    // SAFETY: `dir` is an open handle for this synchronous call, `data` is a whole REPARSE_DATA_BUFFER of the length
    // passed, and FSCTL_SET_REPARSE_POINT writes no output.
    let ok = unsafe {
        DeviceIoControl(
            dir.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
