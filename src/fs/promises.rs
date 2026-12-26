use crate::{fs, fs_copy::CopyPolicy, fs_handle::job};
use std::io;
pub fn statNumbersTask(
    path: &str,
    follow: bool,
) -> impl Future<Output = io::Result<[i64; 4]>> + use<> {
    let path = path.to_owned();
    job(move || fs::statNumbers(&path, follow))
}
pub fn statOptionalTask(
    path: &str,
    follow: bool,
    required: bool,
) -> impl Future<Output = io::Result<Option<[i64; 4]>>> + use<> {
    let path = path.to_owned();
    job(move || fs::statOptional(&path, follow, required))
}
pub fn readBytesTask(path: &str) -> impl Future<Output = io::Result<Vec<u8>>> + use<> {
    let path = path.to_owned();
    job(move || fs::readBytes(&path))
}
pub fn readTextTask(
    path: &str,
    encoding: &str,
) -> impl Future<Output = io::Result<String>> + use<> {
    let path = path.to_owned();
    let encoding = encoding.to_owned();
    job(move || fs::readText(&path, &encoding))
}
pub fn writeBytesTask(
    path: &str,
    data: Vec<u8>,
    append: bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::writeBytes(&path, &data, append))
}
pub fn writeTextTask(
    path: &str,
    data: &str,
    append: bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    let data = data.to_owned();
    job(move || fs::writeText(&path, &data, append))
}
pub fn cpNative(
    from: &str,
    to: &str,
    policy: CopyPolicy,
) -> impl Future<Output = io::Result<()>> + use<> {
    let from = from.to_owned();
    let to = to.to_owned();
    job(move || fs::cpNative(&from, &to, policy))
}
pub fn copyContentsTask(
    source: &str,
    target: &str,
) -> impl Future<Output = io::Result<()>> + use<> {
    let source = source.to_owned();
    let target = target.to_owned();
    job(move || fs::copyContents(&source, &target))
}
pub fn makeFolderTask(
    path: &str,
    parents: bool,
) -> impl Future<Output = io::Result<Option<String>>> + use<> {
    let path = path.to_owned();
    job(move || fs::makeFolder(&path, parents))
}
pub fn makeTemporaryTask(prefix: &str) -> impl Future<Output = io::Result<String>> + use<> {
    let prefix = prefix.to_owned();
    job(move || fs::makeTemporary(&prefix))
}
pub fn listFolderTask(path: &str) -> impl Future<Output = io::Result<Vec<String>>> + use<> {
    let path = path.to_owned();
    job(move || fs::listFolder(&path))
}
pub fn renameEntryTask(source: &str, target: &str) -> impl Future<Output = io::Result<()>> + use<> {
    let source = source.to_owned();
    let target = target.to_owned();
    job(move || fs::renameEntry(&source, &target))
}
pub fn makeLinkTask(target: &str, path: &str) -> impl Future<Output = io::Result<()>> + use<> {
    let target = target.to_owned();
    let path = path.to_owned();
    job(move || fs::makeLink(&target, &path))
}
pub fn removeFileTask(path: &str) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::removeFile(&path))
}
pub fn removeEntryTask(
    path: &str,
    force: bool,
    recursive: bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::removeEntry(&path, force, recursive))
}
pub fn accessPathTask(path: &str, mode: u32) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::accessPath(&path, mode))
}
pub fn changeModeTask(path: &str, mode: u32) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::changeMode(&path, mode))
}
pub fn changeOwnerTask(
    path: &str,
    uid: i32,
    gid: i32,
    follow: bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::changeOwner(&path, uid, gid, follow))
}
pub fn changeTimesTask(
    path: &str,
    atime: f64,
    mtime: f64,
    follow: bool,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::changeTimes(&path, atime, mtime, follow))
}
pub fn makeHardLinkTask(
    path: &str,
    destination: &str,
) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    let destination = destination.to_owned();
    job(move || fs::makeHardLink(&path, &destination))
}
pub fn readLinkTask(path: &str) -> impl Future<Output = io::Result<String>> + use<> {
    let path = path.to_owned();
    job(move || fs::readLink(&path))
}
pub fn removeFolderTask(path: &str) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::removeFolder(&path))
}
pub fn truncateFileTask(path: &str, length: i64) -> impl Future<Output = io::Result<()>> + use<> {
    let path = path.to_owned();
    job(move || fs::truncateFile(&path, length))
}
pub fn fileSystemNumbersTask(path: &str) -> impl Future<Output = io::Result<[i64; 7]>> + use<> {
    let path = path.to_owned();
    job(move || fs::fileSystemNumbers(&path))
}
pub struct DirectoryPage {
    names: Vec<String>,
    kinds: Vec<u8>,
}
impl DirectoryPage {
    pub fn takeNames(&mut self) -> Vec<String> {
        std::mem::take(&mut self.names)
    }
    pub fn takeKinds(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.kinds)
    }
}
pub fn directoryTask(path: &str) -> impl Future<Output = io::Result<DirectoryPage>> + use<> {
    let p = path.to_owned();
    job(move || {
        let mut kinds = vec![];
        let names = fs::directoryKinds(&p, &mut kinds)?;
        Ok(DirectoryPage { names, kinds })
    })
}
