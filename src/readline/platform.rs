use encoding_rs::{Decoder, UTF_8};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use unicode_width::UnicodeWidthChar;
#[derive(Clone)]
pub struct Editor(Rc<RefCell<Reader>>);
impl PartialEq for Editor {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
struct Reader {
    prompt: String,
    terminal: bool,
    delay: Duration,
    tab: usize,
    ended: bool,
    decoder: Decoder,
    display: String,
    cr: Option<Instant>,
    edit: Edit,
}
#[derive(Default)]
struct Edit {
    left: Vec<char>,
    right: Vec<char>,
    history: Vec<String>,
    size: usize,
    unique: bool,
    saved: String,
    selected: usize,
    esc: u8,
    arg: usize,
}
impl Edit {
    fn text(&self) -> String {
        self.left.iter().chain(self.right.iter().rev()).collect()
    }
    fn remember(&mut self, line: &str) {
        self.selected = 0;
        self.saved.clear();
        self.esc = 0;
        if self.size == 0 || line.is_empty() || self.history.last().is_some_and(|s| s == line) {
            return;
        }
        if self.unique {
            self.history.retain(|s| s != line)
        }
        self.history.push(line.to_owned());
        if self.history.len() > self.size {
            self.history.drain(..self.history.len() - self.size);
        }
    }
    fn select(&mut self, up: bool, n: usize) {
        let next = if up {
            (self.selected + n).min(self.history.len())
        } else {
            self.selected.saturating_sub(n)
        };
        if next == self.selected {
            return;
        }
        if self.selected == 0 {
            self.saved = self.text()
        }
        self.selected = next;
        let s = if next == 0 {
            &self.saved
        } else {
            &self.history[self.history.len() - next]
        };
        self.left = s.chars().collect();
        self.right.clear()
    }
    fn shift(&mut self, left: bool, n: usize) {
        let (a, b) = if left {
            (&mut self.left, &mut self.right)
        } else {
            (&mut self.right, &mut self.left)
        };
        b.extend(a.drain(a.len().saturating_sub(n)..).rev());
    }
    fn sequence(&mut self, ch: char) -> bool {
        if self.esc == 1 {
            self.esc = if matches!(ch, '[' | 'O') { 2 } else { 0 };
            self.arg = 0;
            return false;
        }
        if let Some(d) = ch.to_digit(10) {
            self.arg = (10 * self.arg + d as usize).min(
                (self.left.len() + self.right.len())
                    .max(self.history.len())
                    .max(5),
            );
            return false;
        }
        if ch < '@' {
            return false;
        }
        self.esc = 0;
        let n = self.arg.max(1);
        match (ch, self.arg) {
            ('A' | 'B', _) => self.select(ch == 'A', n),
            ('C' | 'D', _) => self.shift(ch == 'D', n),
            ('H', _) | ('~', 1) => self.shift(true, usize::MAX),
            ('F', _) | ('~', 4) => self.shift(false, usize::MAX),
            ('~', 3) if !self.right.is_empty() => {
                self.right.pop();
            }
            _ => return false,
        }
        true
    }
    fn key(&mut self, ch: char) -> bool {
        if ch == '\x1b' {
            self.esc = 1;
            return false;
        }
        if self.esc != 0 {
            return self.sequence(ch);
        }
        match ch as u32 {
            8 | 127 => {
                self.left.pop();
            }
            4 if !self.right.is_empty() => {
                self.right.pop();
            }
            1 | 5 => self.shift(ch == '\x01', usize::MAX),
            2 | 6 => self.shift(ch == '\x02', 1),
            21 => self.left.clear(),
            11 => self.right.clear(),
            23 => {
                while self.left.last() == Some(&' ') {
                    self.left.pop();
                }
                while self.left.last().is_some_and(|&x| x != ' ') {
                    self.left.pop();
                }
            }
            16 | 14 => self.select(ch == '\x10', 1),
            9 | 32.. => self.left.push(ch),
            _ => return false,
        }
        true
    }
}
impl Reader {
    fn render(&mut self) {
        let mut pos = 0;
        let mut escape = 0;
        for ch in self.prompt.chars().chain(self.edit.left.iter().copied()) {
            match (escape, ch) {
                (_, '\x1b') => escape = 1,
                (1, '[') => escape = 2,
                (1, _) | (2, '@'..='~') => escape = 0,
                (2, _) => (),
                (_, '\t') => pos += self.tab - pos % self.tab,
                (_, '\r' | '\n') => pos = 0,
                _ => pos += ch.width().unwrap_or(0),
            }
        }
        self.display.push_str(&format!(
            "\x1b[1G\x1b[0J{}{}\x1b[{}G",
            self.prompt,
            self.edit.text(),
            pos + 1
        ))
    }
    fn complete(&mut self, lines: &mut Vec<String>) {
        let text = self.edit.text();
        if self.terminal {
            self.edit.remember(&text);
            self.display.push_str("\r\n")
        }
        self.edit.left.clear();
        self.edit.right.clear();
        lines.push(text)
    }
    fn consume(&mut self, s: &str, end: bool) -> Vec<String> {
        let mut lines = vec![];
        if self.ended {
            return lines;
        }
        let mut redraw = false;
        for ch in s.chars() {
            if self
                .cr
                .take()
                .is_some_and(|t| ch == '\n' && t.elapsed() <= self.delay)
            {
                continue;
            }
            if matches!(ch, '\r' | '\n') {
                if ch == '\r' {
                    self.cr = Some(Instant::now())
                }
                if redraw {
                    self.render();
                    redraw = false
                }
                self.complete(&mut lines)
            } else if !self.terminal {
                self.edit.left.push(ch)
            } else if ch == '\x03'
                || (ch == '\x04' && self.edit.left.is_empty() && self.edit.right.is_empty())
            {
                self.ended = true;
                break;
            } else {
                redraw |= self.edit.key(ch)
            }
        }
        if redraw {
            self.render()
        }
        if end {
            if !self.edit.left.is_empty() || !self.edit.right.is_empty() {
                self.complete(&mut lines)
            }
            self.ended = true
        }
        lines
    }
}
impl Editor {
    pub fn new(prompt: &str, terminal: bool, delay: u32, tab: u32) -> Self {
        Self(Rc::new(RefCell::new(Reader {
            prompt: prompt.into(),
            terminal,
            delay: Duration::from_millis(delay.max(100) as u64),
            tab: tab.max(1) as usize,
            ended: false,
            decoder: UTF_8.new_decoder_without_bom_handling(),
            display: String::new(),
            cr: None,
            edit: Edit::default(),
        })))
    }
    pub fn history(&self, n: u32, unique: bool) {
        let mut r = self.0.borrow_mut();
        r.edit.size = n as usize;
        r.edit.unique = unique
    }
    pub fn read(&self, data: Option<Vec<u8>>) -> Vec<String> {
        let mut r = self.0.borrow_mut();
        if r.ended {
            return vec![];
        }
        let bytes = data.as_deref().unwrap_or_default();
        let mut s = String::with_capacity(r.decoder.max_utf8_buffer_length(bytes.len()).unwrap());
        let (_, consumed, _) = r.decoder.decode_to_string(bytes, &mut s, data.is_none());
        debug_assert_eq!(consumed, bytes.len());
        r.consume(&s, data.is_none())
    }
    pub fn write(&self, s: &str) -> Vec<String> {
        self.0.borrow_mut().consume(s, false)
    }
    pub fn output(&self) -> String {
        std::mem::take(&mut self.0.borrow_mut().display)
    }
    pub fn closed(&self) -> bool {
        self.0.borrow().ended
    }
    pub fn prompt(&self, preserve: bool) {
        let mut r = self.0.borrow_mut();
        if r.ended {
            return;
        }
        if r.terminal {
            if !preserve {
                r.edit.shift(true, usize::MAX)
            }
            r.render()
        } else {
            let s = r.prompt.clone();
            r.display.push_str(&s)
        }
    }
    pub fn getPrompt(&self) -> String {
        self.0.borrow().prompt.clone()
    }
    pub fn setPrompt(&self, s: &str) {
        self.0.borrow_mut().prompt = s.into()
    }
    pub fn close(&self) {
        self.0.borrow_mut().ended = true
    }
}
