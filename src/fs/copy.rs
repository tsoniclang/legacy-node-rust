use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::{FileTypeExt, MetadataExt, symlink},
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
        if self.metadata(src)?.is_dir() {
            let src_root = src.canonicalize()?;
            let absolute = std::path::absolute(dst)?;
            if let Some(parent) = absolute.ancestors().find(|p| p.exists()) {
                if parent.canonicalize()?.starts_with(src_root) {
                    return Err(io::Error::other(
                        "ERR_FS_CP_EINVAL: Cannot copy a directory into itself",
                    ));
                }
            }
        }
        let mut visited = HashSet::new();
        self.copy(src, dst, &mut visited)
    }
    fn metadata(&self, path: &Path) -> io::Result<fs::Metadata> {
        if self.links.follow {
            path.metadata()
        } else {
            path.symlink_metadata()
        }
    }
    fn copy(&self, src: &Path, dst: &Path, seen: &mut HashSet<(u64, u64)>) -> io::Result<()> {
        let meta = self.metadata(src)?;
        let kind = meta.file_type();
        if kind.is_fifo() {
            return Err(io::Error::other("ERR_FS_CP_FIFO_PIPE: Cannot copy a FIFO"));
        }
        if kind.is_socket() {
            return Err(io::Error::other("ERR_FS_CP_SOCKET: Cannot copy a socket"));
        }
        if !(kind.is_file() || kind.is_dir() || kind.is_symlink()) {
            return Err(io::Error::other("ERR_FS_CP_UNKNOWN: Unsupported file type"));
        }
        let key = (meta.dev(), meta.ino());
        if seen.contains(&key) {
            return Err(io::Error::other(
                "ERR_FS_CP_EINVAL: Cannot copy a directory into itself",
            ));
        }
        if !self.prepare_target(dst, &meta)? {
            return Ok(());
        }
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?
        }
        if meta.is_dir() {
            self.directory(src, dst, &meta, seen)?;
        } else if meta.is_symlink() {
            self.link(src, dst)?;
        } else {
            fs::copy(src, dst)?;
            if self.times {
                fs::File::open(dst)?.set_times(
                    fs::FileTimes::new()
                        .set_accessed(meta.accessed()?)
                        .set_modified(meta.modified()?),
                )?
            }
        }
        Ok(())
    }

    fn prepare_target(&self, dst: &Path, meta: &fs::Metadata) -> io::Result<bool> {
        let key = (meta.dev(), meta.ino());
        let target = match self.metadata(dst) {
            Ok(target) => Some(target),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if let Some(target) = target {
            if key == (target.dev(), target.ino()) {
                return Err(io::Error::other(
                    "ERR_FS_CP_EINVAL: Source and destination must not be the same",
                ));
            }
            if meta.is_dir() != target.is_dir() {
                return Err(io::Error::other(if meta.is_dir() {
                    "ERR_FS_CP_DIR_TO_NON_DIR: Cannot overwrite a non-directory"
                } else {
                    "ERR_FS_CP_NON_DIR_TO_DIR: Cannot overwrite a directory"
                }));
            }
            if !meta.is_dir() {
                if !self.force {
                    return if self.error {
                        Err(io::Error::other("ERR_FS_CP_EEXIST: Target already exists"))
                    } else {
                        Ok(false)
                    };
                }
                fs::remove_file(dst)?;
            }
        }
        Ok(true)
    }

    fn directory(
        &self,
        src: &Path,
        dst: &Path,
        meta: &fs::Metadata,
        seen: &mut HashSet<(u64, u64)>,
    ) -> io::Result<()> {
        let key = (meta.dev(), meta.ino());
        if !self.recursive {
            return Err(io::Error::other(
                "ERR_FS_EISDIR: Directory requires recursion",
            ));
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
        Ok(())
    }

    fn link(&self, src: &Path, dst: &Path) -> io::Result<()> {
        let mut link = fs::read_link(src)?;
        if !self.links.verbatim && link.is_relative() {
            let target = std::path::absolute(src.parent().unwrap_or(Path::new(".")).join(link))?;
            link = std::path::PathBuf::new();
            for component in target.components() {
                match component {
                    std::path::Component::ParentDir => {
                        link.pop();
                    }
                    _ => link.push(component.as_os_str()),
                }
            }
        }
        symlink(link, dst)
    }
}
