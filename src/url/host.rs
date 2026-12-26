use crate::intl_icu::ICU;
use idna::uts46::{AsciiDenyList, DnsLength, Hyphens};
pub fn nativeDomainToAscii(service: &ICU, domain: &str) -> Option<String> {
    service
        .domains()
        .to_ascii(
            domain.as_bytes(),
            AsciiDenyList::EMPTY,
            Hyphens::Allow,
            DnsLength::Ignore,
        )
        .ok()
        .map(|s| s.into_owned())
}
pub fn nativeDomainToUnicode(service: &ICU, domain: &str) -> Option<String> {
    let (s, status) =
        service
            .domains()
            .to_unicode(domain.as_bytes(), AsciiDenyList::EMPTY, Hyphens::Allow);
    status.ok().map(|_| s.into_owned())
}
