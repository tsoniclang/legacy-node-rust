use crate::intl_icu::ICU;
use idna::uts46::{AsciiDenyList, DnsLength, Hyphens, Uts46};

static DOMAINS: Uts46 = Uts46::new();

pub fn nativeDomainToAscii(_: &ICU, domain: &str) -> Option<String> {
    DOMAINS
        .to_ascii(
            domain.as_bytes(),
            AsciiDenyList::EMPTY,
            Hyphens::Allow,
            DnsLength::Ignore,
        )
        .ok()
        .map(|s| s.into_owned())
}
pub fn nativeDomainToUnicode(_: &ICU, domain: &str) -> Option<String> {
    let (s, status) = DOMAINS.to_unicode(domain.as_bytes(), AsciiDenyList::EMPTY, Hyphens::Allow);
    status.ok().map(|_| s.into_owned())
}
