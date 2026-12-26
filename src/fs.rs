use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
};

pub(crate) fn problem(call: &str, path: &str, e: io::Error) -> io::Error {
    if path.contains('\0') {
        return io::Error::new(
            io::ErrorKind::InvalidInput,
            "ERR_INVALID_ARG_VALUE: A path or a name must not contain the character U+0000",
        );
    }
    let Some(code) = e.raw_os_error() else {
        return e;
    };
    let name = crate::system_errno::name(code);
    let message = e.to_string();
    let desc = message.split(" (os error ").next().unwrap_or(&message);
    io::Error::new(e.kind(), format!("{name}: {desc}, {call} '{path}'"))
}
fn at<T>(call: &str, path: &str, r: io::Result<T>) -> io::Result<T> {
    r.map_err(|e| problem(call, path, e))
}
pub fn statNumbers(path: &str, follow: bool) -> io::Result<[i64; 4]> {
    let m = at(
        if follow { "stat" } else { "lstat" },
        path,
        if follow {
            fs::metadata(path)
        } else {
            fs::symlink_metadata(path)
        },
    )?;
    Ok([m.mode() as i64, m.size() as i64, m.mtime(), m.mtime_nsec()])
}
pub fn statOptional(path: &str, follow: bool, required: bool) -> io::Result<Option<[i64; 4]>> {
    match statNumbers(path, follow) {
        Err(e) if !required && e.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}
pub fn pathExists(path: &str) -> bool {
    Path::new(path).exists()
}
pub fn readBytes(path: &str) -> io::Result<Vec<u8>> {
    at("open", path, fs::read(path))
}
pub fn readText(path: &str, encoding: &str) -> io::Result<String> {
    Ok(crate::string_decoder::decode(&readBytes(path)?, encoding))
}
pub fn writeBytes(path: &str, data: &[u8], append: bool) -> io::Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(path);
    at("open", path, file.and_then(|mut f| f.write_all(data)))
}
pub fn writeText(path: &str, data: &str, append: bool) -> io::Result<()> {
    writeBytes(path, data.as_bytes(), append)
}
pub fn copyContents(source: &str, target: &str) -> io::Result<()> {
    let mut input = at("copyfile", source, fs::File::open(source))?;
    let src = input.metadata()?;
    if src.is_dir() {
        return Err(problem(
            "copyfile",
            source,
            io::Error::from_raw_os_error(libc::EISDIR),
        ));
    }
    let mut output = at(
        "copyfile",
        target,
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(target),
    )?;
    let dst = output.metadata()?;
    if (src.dev(), src.ino()) == (dst.dev(), dst.ino()) {
        return Ok(());
    }
    at("copyfile", target, output.set_len(0))?;
    at("copyfile", target, io::copy(&mut input, &mut output))?;
    at(
        "copyfile",
        target,
        output.set_permissions(src.permissions()),
    )
}
pub fn makeFolder(path: &str, parents: bool) -> io::Result<Option<String>> {
    if !parents || path.is_empty() {
        return at("mkdir", path, fs::create_dir(path)).map(|_| None);
    }
    let mut first = None;
    let mut pending = Vec::new();
    for p in Path::new(path).ancestors() {
        if p.as_os_str().is_empty() || p.is_dir() {
            break;
        }
        pending.push(p);
    }
    for p in pending.into_iter().rev() {
        match fs::create_dir(p) {
            Ok(()) => {
                first.get_or_insert_with(|| p.to_string_lossy().into_owned());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && p.is_dir() => (),
            Err(e) => return at("mkdir", path, Err(e)),
        }
    }
    Ok(first)
}
pub fn listFolder(path: &str) -> io::Result<Vec<String>> {
    let mut names = at("scandir", path, fs::read_dir(path))?
        .map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}
pub fn fullPath(path: &str) -> io::Result<String> {
    Ok(at("realpath", path, fs::canonicalize(path))?
        .to_string_lossy()
        .into_owned())
}
pub fn renameEntry(source: &str, target: &str) -> io::Result<()> {
    at("rename", source, fs::rename(source, target))
}
pub fn makeLink(target: &str, path: &str) -> io::Result<()> {
    at("symlink", path, symlink(target, path))
}
pub fn removeFile(path: &str) -> io::Result<()> {
    at("unlink", path, fs::remove_file(path))
}
pub fn removeEntry(path: &str, force: bool, recursive: bool) -> io::Result<()> {
    let result = fs::symlink_metadata(path).and_then(|m| {
        if !m.is_dir() {
            fs::remove_file(path)
        } else if recursive {
            fs::remove_dir_all(path)
        } else {
            Err(io::ErrorKind::IsADirectory.into())
        }
    });
    if force
        && result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        Ok(())
    } else {
        at("rm", path, result)
    }
}
use crate::fs_copy::CopyPolicy;
use std::{
    ffi::CString,
    os::unix::fs::{self as unix, PermissionsExt},
};
pub fn cpNative(from: &str, to: &str, policy: CopyPolicy) -> io::Result<()> {
    at("cp", from, policy.run(Path::new(from), Path::new(to)))
}
fn cpath(path: &str) -> io::Result<CString> {
    CString::new(path).map_err(io::Error::other)
}
pub fn makeTemporary(prefix: &str) -> io::Result<String> {
    let mut buf = cpath(&format!("{prefix}XXXXXX"))?.into_bytes_with_nul();
    // SAFETY: writable NUL-terminated template ending in six X characters.
    if unsafe { libc::mkdtemp(buf.as_mut_ptr().cast()) }.is_null() {
        return at("mkdtemp", prefix, Err(io::Error::last_os_error()));
    }
    buf.pop();
    String::from_utf8(buf).map_err(io::Error::other)
}
pub fn accessPath(path: &str, mode: u32) -> io::Result<()> {
    let p = cpath(path)?;
    // SAFETY: p remains a valid C string through access.
    if unsafe { libc::access(p.as_ptr(), mode as i32) } != 0 {
        return at("access", path, Err(io::Error::last_os_error()));
    }
    Ok(())
}
pub fn changeMode(path: &str, mode: u32) -> io::Result<()> {
    at(
        "chmod",
        path,
        fs::set_permissions(path, fs::Permissions::from_mode(mode)),
    )
}
pub fn changeOwner(path: &str, uid: i32, gid: i32, follow: bool) -> io::Result<()> {
    let args = (u32::try_from(uid).ok(), u32::try_from(gid).ok());
    at(
        if follow { "chown" } else { "lchown" },
        path,
        if follow {
            unix::chown(path, args.0, args.1)
        } else {
            unix::lchown(path, args.0, args.1)
        },
    )
}
pub fn changeTimes(path: &str, atime: f64, mtime: f64, follow: bool) -> io::Result<()> {
    let p = cpath(path)?;
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if atime < 0.0 || mtime < 0.0 {
        // SAFETY: now is writable for the duration of the call.
        if unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut now) } != 0 {
            return Err(io::Error::last_os_error());
        }
        now.tv_nsec = now.tv_nsec / 1_000_000 * 1_000_000;
    }
    let timestamp = |t: f64| -> io::Result<libc::timespec> {
        if t < 0.0 {
            return Ok(now);
        }
        if t >= 9223372036854775808.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR_OUT_OF_RANGE: The time in seconds is not representable",
            ));
        }
        Ok(libc::timespec {
            tv_sec: t as _,
            tv_nsec: (t.fract() * 1e9) as _,
        })
    };
    let times = [timestamp(atime)?, timestamp(mtime)?];
    // SAFETY: p and both timespec values live across utimensat.
    if unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            p.as_ptr(),
            times.as_ptr(),
            if follow { 0 } else { libc::AT_SYMLINK_NOFOLLOW },
        )
    } != 0
    {
        return at(
            if follow { "utimes" } else { "lutimes" },
            path,
            Err(io::Error::last_os_error()),
        );
    }
    Ok(())
}
pub fn makeHardLink(path: &str, destination: &str) -> io::Result<()> {
    at("link", path, fs::hard_link(path, destination))
}
pub fn readLink(path: &str) -> io::Result<String> {
    Ok(at("readlink", path, fs::read_link(path))?
        .to_string_lossy()
        .into_owned())
}
pub fn removeFolder(path: &str) -> io::Result<()> {
    at("rmdir", path, fs::remove_dir(path))
}
pub fn truncateFile(path: &str, length: i64) -> io::Result<()> {
    at(
        "truncate",
        path,
        OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_len(length as u64)),
    )
}
pub fn fileSystemNumbers(path: &str) -> io::Result<[i64; 7]> {
    let p = cpath(path)?;
    let mut info = std::mem::MaybeUninit::uninit();
    // SAFETY: statfs writes a complete struct to info on success only.
    let m = unsafe {
        if libc::statfs(p.as_ptr(), info.as_mut_ptr()) != 0 {
            return at("statfs", path, Err(io::Error::last_os_error()));
        }
        info.assume_init()
    };
    Ok([
        m.f_type as i64,
        m.f_bsize as i64,
        m.f_blocks as i64,
        m.f_bfree as i64,
        m.f_bavail as i64,
        m.f_files as i64,
        m.f_ffree as i64,
    ])
}
pub fn directoryKinds(path: &str, kinds: &mut Vec<u8>) -> io::Result<Vec<String>> {
    let mut rows = Vec::new();
    for entry in at("scandir", path, fs::read_dir(path))? {
        let e = entry?;
        // read_dir usually has the kind. Only special files need mode bits.
        let kind = e.file_type()?;
        let code = if kind.is_dir() {
            4
        } else if kind.is_file() {
            8
        } else if kind.is_symlink() {
            10
        } else {
            ((fs::symlink_metadata(e.path())?.mode() >> 12) & 15) as u8
        };
        rows.push((e.file_name().to_string_lossy().into_owned(), code));
    }
    rows.sort();
    let (names, types) = rows.into_iter().unzip();
    *kinds = types;
    Ok(names)
}
