pub fn asciiRun(data: &[u8], mark: u8) -> u32 {
    data.iter()
        .take_while(|&&b| (32..=126).contains(&b) && b != mark)
        .count() as u32
}
