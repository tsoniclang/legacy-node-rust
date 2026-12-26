use std::{
    env,
    io::{self, Write},
};
pub fn programArguments() -> Vec<String> {
    let mut args: Vec<_> = env::args_os()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let exe = env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| args.first().cloned().unwrap_or_default());
    args.insert(0, exe);
    args
}
pub fn endProgram(code: i32) -> ! {
    std::process::exit(code)
}
pub fn writeStream(error: bool, text: &str) -> io::Result<()> {
    fn write(mut out: impl Write, text: &str) -> io::Result<()> {
        out.write_all(text.as_bytes())?;
        out.flush()
    }
    if error {
        write(io::stderr().lock(), text)
    } else {
        write(io::stdout().lock(), text)
    }
}
