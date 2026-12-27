// flate2 1 with zlib, hex 0.4, openssl 0.10, url 2
use flate2::{Compression, write::GzEncoder};
use openssl::{hash::MessageDigest, pkey::PKey, sign::Signer};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    rc::Rc,
    time::Instant,
};

fn walk(root: &Path, folder: &Path, names: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        names.push(path.strip_prefix(root).unwrap().to_owned());
        if entry.file_type().unwrap().is_dir() {
            walk(root, &path, names);
        }
    }
}

fn files(name: &str) -> usize {
    let mut total = 0;
    match name {
        "whole" => {
            for _ in 0..64 {
                let data = fs::read("data").unwrap();
                fs::write("written", &data).unwrap();
                total += data.len();
            }
        }
        "stream" => {
            for _ in 0..32 {
                let mut input = fs::File::open("data").unwrap();
                let mut output = fs::File::create("written").unwrap();
                total += io::copy(&mut input, &mut output).unwrap() as usize;
            }
        }
        "walk" => {
            for _ in 0..128 {
                let mut names = Vec::new();
                walk(Path::new("tree"), Path::new("tree"), &mut names);
                assert_eq!(names.len(), 264);
                total += names.iter().map(|p| p.as_os_str().len()).sum::<usize>();
            }
        }
        _ => unreachable!(),
    }
    total
}

fn events() -> usize {
    let count = Cell::new(0u32);
    let first = |n| count.set(count.get() + n);
    let second = |n| count.set(count.get() + n);
    let listeners: Rc<[Box<dyn Fn(u32) + '_>]> =
        Rc::from([Box::new(first) as Box<dyn Fn(u32)>, Box::new(second)]);
    let events = RefCell::new(HashMap::from([(String::from("message"), listeners)]));
    for i in 0..200000 {
        // Release the map before dispatch. A callback can change the next snapshot.
        let snapshot = events.borrow().get("message").unwrap().clone();
        for listener in snapshot.iter() {
            listener(i % 7);
        }
    }
    events.borrow_mut().clear();
    count.get() as usize
}

fn digest(data: &[u8], keyed: bool) -> usize {
    let expected = if keyed {
        "cdb208c11869d0a88351f64e1f883a1f276f997a754f0a147410f20474f675c1"
    } else {
        "d147c9d5f260f9e1991b277d145d31f04e04cab39b728d62ec210454351df5e3"
    };
    let mut total = 0;
    for _ in 0..2000 {
        let value = if keyed {
            let key = PKey::hmac(b"sample key").unwrap();
            let mut mac = Signer::new(MessageDigest::sha256(), &key).unwrap();
            let mut bytes = [0u8; 32];
            let n = mac.sign_oneshot(&mut bytes, data).unwrap();
            hex::encode(&bytes[..n])
        } else {
            hex::encode(openssl::hash::hash(MessageDigest::sha256(), data).unwrap())
        };
        assert_eq!(value, expected);
        total += value.len();
    }
    total
}

fn normalize(path: &str) -> PathBuf {
    let mut result = PathBuf::new();
    for part in Path::new(path).components() {
        match part {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => (),
            _ => result.push(part),
        }
    }
    result
}

pub fn bench(name: &str) -> (u128, usize) {
    let data = fs::read("unicode").unwrap();
    let text = fs::read_to_string("unicode").unwrap();
    let mut total = 0;
    let start = Instant::now();
    match name {
        "whole" | "stream" | "walk" => total = files(name),
        "events" => total = events(),
        "hash" | "hmac" => total = digest(&data, name == "hmac"),
        "gzip" => {
            for _ in 0..1000 {
                let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(&data).unwrap();
                let bytes = encoder.finish().unwrap();
                assert_eq!(&bytes[..2], &[31, 139]);
                total += bytes.len();
            }
        }
        "buffer" => {
            for i in 0..1000 {
                let bytes = text.as_bytes().to_vec();
                assert_eq!(bytes.len(), data.len());
                assert_eq!(bytes[i], data[i]);
                total += bytes.len();
            }
        }
        "path" => {
            for _ in 0..50000 {
                let path = normalize("/srv/site/../public//assets/./style.css");
                assert_eq!(path, Path::new("/srv/public/assets/style.css"));
                total += path.as_os_str().len();
            }
        }
        "url" => {
            for _ in 0..50000 {
                let url = url::Url::parse("https://example.org/docs/../guide/start?section=1#top")
                    .unwrap();
                let path = url.path().to_owned();
                let host = url.host_str().unwrap().to_owned();
                assert_eq!(host, "example.org");
                assert_eq!(path, "/guide/start");
                total += path.len();
            }
        }
        _ => panic!("unknown node case"),
    }
    (start.elapsed().as_nanos(), total)
}
