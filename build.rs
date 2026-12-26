#[cfg(feature = "http2")]
fn main() {
    let root = "native/nghttp2/lib";
    println!("cargo:rerun-if-changed={root}");
    let mut sources: Vec<_> = std::fs::read_dir(root)
        .expect("missing nghttp2 sources, run npm run prepare:http2 in the node-rust checkout")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "c"))
        .collect();
    sources.sort();
    // Both supported Unix targets have these headers and a monotonic clock.
    cc::Build::new()
        .include(root)
        .include("native/nghttp2/lib/includes")
        .define("NGHTTP2_STATICLIB", "1")
        .define("HAVE_ARPA_INET_H", "1")
        .define("HAVE_NETINET_IN_H", "1")
        .define("HAVE_CLOCK_GETTIME", "1")
        .define("HAVE_DECL_CLOCK_MONOTONIC", "1")
        .flag("-fvisibility=hidden")
        .files(sources)
        .compile("tsonic_nghttp2");
}

#[cfg(not(feature = "http2"))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}
