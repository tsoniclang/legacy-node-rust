use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
};
pub struct CopyLinks {
    follow: bool,
    verbatim: bool,
}
impl CopyLinks {
    pub fn new(follow: bool, verbatim: bool) -> Self {
        Self { follow, verbatim }
    }
}
pub struct CopyPolicy {
    recursive: bool,
    force: bool,
    error: bool,
    times: bool,
    links: CopyLinks,
}
impl CopyPolicy {
    pub fn new(
        recursive: bool,
        force: bool,
        errorOnExist: bool,
        timestamps: bool,
        links: CopyLinks,
    ) -> Self {
        Self {
            recursive,
            force,
            error: errorOnExist,
            times: timestamps,
            links,
        }
    }
    pub(crate) fn run(&self, src: &Path, dst: &Path) -> io::Result<()> {
        if src.is_dir() {
            let src_root = src.canonicalize()?;
            let absolute = std::path::absolute(dst)?;
            if let Some(parent) = absolute.ancestors().find(|p| p.exists()) {
                if parent.canonicalize()?.starts_with(src_root) {
                    return Err(io::Error::other("Cannot copy a directory into itself"));
                }
            }
        }
        let mut visited = HashSet::new();
        self.copy(src, dst, &mut visited)
    }
    fn copy(&self, src: &Path, dst: &Path, seen: &mut HashSet<(u64, u64)>) -> io::Result<()> {
        let meta = if self.links.follow {
            src.metadata()?
        } else {
            src.symlink_metadata()?
        };
        let key = (meta.dev(), meta.ino());
        if seen.contains(&key) {
            return Err(io::Error::other("Cannot copy a directory into itself"));
        }
        if let Ok(target) = dst.symlink_metadata() {
            if key == (target.dev(), target.ino()) {
                return Err(io::Error::other(
                    "Source and destination must not be the same",
                ));
            }
            if meta.is_dir() != target.is_dir() {
                return Err(io::Error::other("Cannot overwrite a different file type"));
            }
            if !meta.is_dir() {
                if !self.force {
                    return if self.error {
                        Err(io::ErrorKind::AlreadyExists.into())
                    } else {
                        Ok(())
                    };
                }
                fs::remove_file(dst)?;
            }
        }
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?
        }
        if meta.is_dir() {
            if !self.recursive {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            let created = !dst.exists();
            if created {
                fs::create_dir(dst)?
            }
            let target = dst.metadata()?;
            let target_key = (target.dev(), target.ino());
            seen.insert(key);
            seen.insert(target_key);
            for child in fs::read_dir(src)? {
                let child = child?;
                self.copy(&child.path(), &dst.join(child.file_name()), seen)?;
            }
            seen.remove(&key);
            seen.remove(&target_key);
            if created {
                fs::set_permissions(dst, meta.permissions())?
            }
        } else if meta.is_symlink() {
            let mut link = fs::read_link(src)?;
            if !self.links.verbatim && link.is_relative() {
                link = std::path::absolute(src.parent().unwrap_or(Path::new(".")).join(link))?
            }
            symlink(link, dst)?;
        } else if meta.is_file() {
            fs::copy(src, dst)?;
            if self.times {
                fs::File::open(dst)?.set_times(
                    fs::FileTimes::new()
                        .set_accessed(meta.accessed()?)
                        .set_modified(meta.modified()?),
                )?
            }
        } else {
            return Err(io::Error::other("Unsupported file type"));
        }
        Ok(())
    }
}
