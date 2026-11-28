//! Declaration details that are erased from checker types. The binary layout is
//! tsrs 7.1.0-beta.tsrs5's dist/api/node/protocol.js (protocol version 9).
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

pub struct Source {
    bytes: Vec<u8>,
    nodes: usize,
    text: Vec<u16>,
}

#[derive(Default)]
pub struct Member {
    pub initializer: Option<Value>,
    pub private: bool,
    pub integer: bool,
    pub type_position: Option<usize>,
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Source {
    pub fn decode(encoded: &str) -> Result<Self> {
        let bytes = STANDARD.decode(encoded)?;
        let read = |at| word(&bytes, at).context("invalid tsrs AST header");
        let nodes = read(40)?;
        let root_data = read(nodes + 28 + 20)? & 0xffffff;
        let string = read(read(32)? + root_data)?;
        let offsets = read(24)? + string * 4;
        let base = read(28)?;
        let source = bytes
            .get(base + read(offsets)?..base + read(offsets + 4)?)
            .context("missing source text")?;
        let text = std::str::from_utf8(source)?.encode_utf16().collect();
        Ok(Self { bytes, nodes, text })
    }
    fn field(&self, index: usize, offset: usize) -> Option<usize> {
        word(&self.bytes, self.nodes + index * 28 + offset)
    }
    fn child(&self, index: usize, slot: u32) -> Option<usize> {
        let mask = self.field(index, 20)? as u32;
        if mask & (1 << slot) == 0 {
            return None;
        }
        let mut child = index + 1;
        for _ in 0..(mask & ((1 << slot) - 1)).count_ones() {
            child = self.field(child, 12)?;
        }
        Some(child)
    }
    fn span(&self, index: usize) -> Option<String> {
        String::from_utf16(
            self.text
                .get(self.field(index, 4)?..self.field(index, 8)?)?,
        )
        .ok()
    }
    fn literal(&self, node: usize) -> Option<Value> {
        match self.field(node, 0)? {
            // Type assertions in class initializers are transparent.
            218 => self.child(node, 1).and_then(|n| self.literal(n)),
            236 if self.field(node, 16).and_then(|p| self.field(p, 0)) == Some(307) => {
                self.literal(node + 1)
            }
            14 => {
                // Untagged template strings expose cooked text in the extended string table.
                let ext = word(&self.bytes, 32)? + (self.field(node, 20)? & 0xffffff);
                let index = word(&self.bytes, ext)?;
                let offsets = word(&self.bytes, 24)? + index * 4;
                let base = word(&self.bytes, 28)?;
                let slice = self.bytes.get(
                    base + word(&self.bytes, offsets)?..base + word(&self.bytes, offsets + 4)?,
                )?;
                Some(json!(std::str::from_utf8(slice).ok()?))
            }
            8 | 10 | 96 | 105 | 111 | 211 | 212 | 226 => json5::from_str(&self.span(node)?).ok(),
            _ => None,
        }
    }
    pub fn restore_links(&self, node: usize, mut doc: String) -> String {
        let Some(span) = self.span(node) else {
            return doc;
        };
        let leading = span.trim_start();
        if !leading.starts_with("/**") {
            return doc;
        }
        if let Some((comment, _)) = leading.split_once("*/") {
            static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
                regex::Regex::new(r"\{@link(?:code|plain)?\s+([^}]+)\}").unwrap()
            });
            let mut start = 0;
            for cap in LINK.captures_iter(comment) {
                if let Some(pos) = doc[start..].find(&cap[1]) {
                    let at = start + pos;
                    doc.replace_range(at..at + cap[1].len(), &cap[0]);
                    start = at + cap[0].len();
                }
            }
        }
        doc
    }
    pub fn node_name(&self, node: usize, slot: u32) -> Option<String> {
        self.child(node, slot)
            .and_then(|child| self.span(child))
            .map(|s| s.trim().to_owned())
    }
    pub fn declarations(&self) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for i in 1..(self.bytes.len() - self.nodes) / 28 {
            if matches!(self.field(i, 0), Some(265..=268)) {
                if let Some(name) = self.child(i, 1) {
                    if let (Some(end), Some(pos)) = (self.field(name, 8), self.field(i, 4)) {
                        found.push((end.saturating_sub(1), pos));
                    }
                }
            }
        }
        found
    }

    pub fn member(&self, node: usize, kind: usize) -> Member {
        if self.field(node, 0) != Some(kind) {
            return Member::default();
        }
        let init_slot = if kind == 307 { 1 } else { 4 };
        let private = kind == 174
            && self.child(node, 0).is_some_and(|mods| {
                self.field(mods, 12)
                    .is_some_and(|end| (mods + 1..end).any(|idx| self.field(idx, 0) == Some(122)))
            });
        let integer = self
            .child(node, 3)
            .and_then(|idx| self.span(idx))
            .is_some_and(|s| s.trim() == "integer");
        Member {
            initializer: self
                .child(node, init_slot)
                .and_then(|idx| self.literal(idx)),
            private,
            integer,
            type_position: self
                .child(node, 3)
                .filter(|n| self.field(*n, 0) == Some(185))
                .and_then(|n| self.field(n + 1, 8))
                .map(|end| end - 1),
        }
    }
}
