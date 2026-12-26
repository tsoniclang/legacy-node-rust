use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    sync::{OnceLock, RwLock},
};
type Environment = BTreeMap<OsString, OsString>;
static VARIABLES: OnceLock<RwLock<Environment>> = OnceLock::new();
pub(crate) fn get(name: &str) -> Option<String> {
    let key = std::ffi::OsStr::new(name);
    let value = match VARIABLES.get() {
        None => env::var_os(key),
        Some(vars) => vars
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned(),
    };
    value.map(|v| v.to_string_lossy().into_owned())
}
pub(crate) fn names() -> Vec<String> {
    match VARIABLES.get() {
        None => env::vars_os()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect(),
        Some(vars) => vars
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .map(|k| k.to_string_lossy().into_owned())
            .collect(),
    }
}
pub(crate) fn change(name: &str, value: Option<&str>) {
    let table = VARIABLES.get_or_init(|| RwLock::new(env::vars_os().collect()));
    let mut vars = table.write().unwrap_or_else(|e| e.into_inner());
    match value {
        Some(v) => {
            vars.insert(name.into(), v.into());
        }
        None => {
            vars.remove(std::ffi::OsStr::new(name));
        }
    }
}
pub(crate) fn snapshot() -> Environment {
    VARIABLES
        .get()
        .map(|v| v.read().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_else(|| env::vars_os().collect())
}
