use std::{cell::RefCell, time::SystemTime};

thread_local! {
    static DATE:RefCell<Option<(u64,String)>>=const{RefCell::new(None)};
}

pub fn httpDate() -> String {
    let now = SystemTime::now();
    let second = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    DATE.with_borrow_mut(|cache| {
        if let Some((at, text)) = cache
            && *at == second
        {
            return text.clone();
        }
        let date = httpdate::fmt_http_date(now);
        *cache = Some((second, date.clone()));
        date
    })
}
