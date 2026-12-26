use std::{env, io};
pub fn workingFolder() -> io::Result<String> {
    Ok(env::current_dir()?.to_string_lossy().into_owned())
}
pub fn variable(name: &str) -> Option<String> {
    env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}
