use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
};

fn at<T>(path: &str, r: io::Result<T>) -> io::Result<T> {
    r.map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))
}
pub fn statNumbers(path: &str, follow: bool) -> io::Result<[i64; 4]> {
    let m = at(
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
    at(path, fs::read(path))
}
pub fn readText(path: &str, _encoding: &str) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&readBytes(path)?).into_owned())
}
pub fn writeBytes(path: &str, data: &[u8], append: bool) -> io::Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(path);
    at(path, file.and_then(|mut f| f.write_all(data)))
}
pub fn writeText(path: &str, data: &str, append: bool) -> io::Result<()> {
    writeBytes(path, data.as_bytes(), append)
}
pub fn copyContents(source: &str, target: &str) -> io::Result<()> {
    let mut input = at(source, fs::File::open(source))?;
    let src = input.metadata()?;
    let mut output = at(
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
    at(target, output.set_len(0))?;
    at(target, io::copy(&mut input, &mut output))?;
    at(target, output.set_permissions(src.permissions()))
}
pub fn makeFolder(path: &str, parents: bool) -> io::Result<Option<String>> {
    if !parents || path.is_empty() {
        return at(path, fs::create_dir(path)).map(|_| None);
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
            Err(e) => return at(path, Err(e)),
        }
    }
    Ok(first)
}
pub fn listFolder(path: &str) -> io::Result<Vec<String>> {
    let mut names = at(path, fs::read_dir(path))?
        .map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}
pub fn fullPath(path: &str) -> io::Result<String> {
    Ok(at(path, fs::canonicalize(path))?
        .to_string_lossy()
        .into_owned())
}
pub fn renameEntry(source: &str, target: &str) -> io::Result<()> {
    at(source, fs::rename(source, target))
}
pub fn makeLink(target: &str, path: &str) -> io::Result<()> {
    at(path, symlink(target, path))
}
pub fn removeFile(path: &str) -> io::Result<()> {
    at(path, fs::remove_file(path))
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
        at(path, result)
    }
}
