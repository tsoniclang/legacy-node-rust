// Only memory controllers mounted in this process's namespace are visible.
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

fn path(field: &str) -> PathBuf {
    field.replace(r"\040", " ")
        .replace(r"\011", "\t")
        .replace(r"\012", "\n")
        .replace(r"\134", "\\")
        .into()
}

fn memory(list: &str) -> bool {
    list.split(',').any(|item| item == "memory")
}

fn read(file: &Path, optional: bool) -> io::Result<i64> {
    let text = match fs::read_to_string(file) {
        Err(e) if optional && e.kind() == io::ErrorKind::NotFound => return Ok(i64::MAX),
        result => result?,
    };
    if optional && text.trim() == "max" {
        return Ok(i64::MAX);
    }
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| io::Error::from_raw_os_error(libc::EIO))
}

fn amount(dir: &Path, unified: bool, remaining: bool) -> io::Result<i64> {
    let (max, high, current) = if unified {
        ("memory.max", "memory.high", "memory.current")
    } else {
        ("memory.limit_in_bytes", "memory.soft_limit_in_bytes", "memory.usage_in_bytes")
    };
    let limit = read(&dir.join(max), true)?.min(read(&dir.join(high), true)?);
    // The v1 unlimited sentinel is the signed maximum rounded down to a page.
    if limit == i64::MAX || (!unified && limit >= i64::MAX & !4095) {
        return Ok(i64::MAX);
    }
    if !remaining {
        return Ok(limit);
    }
    Ok((limit - read(&dir.join(current), false)?).max(0))
}

pub(super) fn hierarchy(groups: &str, mounts: &str, remaining: bool) -> io::Result<i64> {
    let (mut v1, mut v2) = (None, None);
    for line in groups.lines() {
        let mut parts = line.splitn(3, ':');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("0"), Some(""), Some(dir)) => v2 = Some(path(dir)),
            (_, Some(names), Some(dir)) if memory(names) => v1 = Some(path(dir)),
            _ => {}
        }
    }
    let mut bound = i64::MAX;
    for line in mounts.lines() {
        let Some((fields, kind)) = line.split_once(" - ") else { continue };
        let mut info = kind.split_ascii_whitespace();
        let (group, unified) = match info.next() {
            Some("cgroup2") => (&v2, true),
            Some("cgroup") if info.nth(1).is_some_and(memory) => (&v1, false),
            _ => continue,
        };
        let Some(group) = group else { continue };
        let mut fields = fields.split_ascii_whitespace().skip(3);
        let (Some(root), Some(mount)) = (fields.next(), fields.next()) else {
            return Err(io::Error::from_raw_os_error(libc::EIO));
        };
        let Ok(relative) = group.strip_prefix(path(root)) else { continue };
        if relative.components().any(|part| part == Component::ParentDir) {
            continue;
        }
        let mount = path(mount);
        let leaf = mount.join(relative);
        for dir in leaf.ancestors() {
            bound = bound.min(amount(dir, unified, remaining)?);
            if dir == mount {
                break;
            }
        }
    }
    Ok(bound)
}

pub(super) fn limit(remaining: bool) -> io::Result<i64> {
    hierarchy(
        &fs::read_to_string("/proc/self/cgroup")?,
        &fs::read_to_string("/proc/self/mountinfo")?,
        remaining,
    )
}
