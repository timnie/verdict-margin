use crate::model::{BlobHash, Sentence};
use sha2::{Digest, Sha256};

pub fn normalize(text: &str) -> String {
    if !text.as_bytes().contains(&b'\r') { return text.to_string(); }
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(i) = rest.find('\r') {
        out.push_str(&rest[..i]);
        out.push('\n');
        rest = rest[i + 1..].strip_prefix('\n').unwrap_or(&rest[i + 1..]);
    }
    out.push_str(rest);
    out
}

pub fn sha256_bytes(bytes: &[u8]) -> BlobHash {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) { let _ = write!(&mut out, "{b:02x}"); }
    BlobHash(out)
}

pub fn sha256_hex(s: &str) -> BlobHash { sha256_bytes(s.as_bytes()) }

fn is_hard_terminator(c: char) -> bool { matches!(c, '。' | '！' | '？' | '!' | '?') }
fn is_trailing_closer(c: char) -> bool { matches!(c, '”' | '’' | '」' | '』' | '）' | ')' | '】' | '"' | '\'') }

fn is_ascii_sentence_period(text: &str, abs_i: usize, p_end: usize) -> bool {
    if text[..abs_i].ends_with('.')
        || text[abs_i + 1..p_end].chars().next().is_some_and(|n| n.is_ascii_digit() || n == '.' || (!n.is_whitespace() && !is_trailing_closer(n)))
    {
        return false;
    }
    let d_start = text[..abs_i].trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let digits = &text[d_start..abs_i];
    if (1..=2).contains(&digits.len()) && digits.parse::<u32>().is_ok_and(|n| n >= 1) {
        let before = text[..d_start].trim_end_matches([' ', '\t']);
        if before.is_empty() || before.ends_with(['\n', '。', '！', '？', '：', '；', '!', '?']) {
            return false;
        }
    }
    let token = text[..abs_i].rsplit(|c: char| !c.is_ascii_alphabetic() && c != '.').next().unwrap_or("");
    !(token.len() == 1 && token.as_bytes()[0].is_ascii_uppercase())
        && !matches!(
            token.to_ascii_lowercase().as_str(),
            "dr" | "mr" | "mrs" | "ms" | "prof" | "fig" | "eq" | "no" | "vs" | "al" | "e.g" | "i.e" | "etc"
        )
}

pub(crate) fn trim_span(text: &str, start: usize, end: usize) -> (usize, usize) {
    let slice = &text[start..end];
    let lead = slice.len() - slice.trim_start().len();
    (start + lead, start + lead + slice[lead..].trim_end().len())
}

pub fn split_paragraphs(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut push = |lo, hi| {
        let (s, e) = trim_span(text, lo, hi);
        if s < e { out.push((s, e)); }
    };
    let (mut seg_start, mut pos) = (0, 0);
    while let Some(rel) = text[pos..].find('\n') {
        let (nl, after) = (pos + rel, &text[pos + rel + 1..]);
        if let Some(w) = after.find(|c: char| !c.is_whitespace() || c == '\n').filter(|&w| after.as_bytes()[w] == b'\n') {
            push(seg_start, nl);
            (seg_start, pos) = (nl + 2 + w, nl + 2 + w);
        } else {
            pos = nl + 1;
        }
    }
    push(seg_start, text.len());
    out
}

pub fn split_sentences(text: &str) -> (Vec<(usize, usize)>, Vec<Vec<Sentence>>) {
    let paras = split_paragraphs(text);
    let by_para = paras.iter().enumerate().map(|(p_idx, &(p_start, p_end))| {
        let mut sents = Vec::new();
        let mut push = |lo, hi| {
            let (start, end) = trim_span(text, lo, hi);
            if start < end { sents.push(Sentence { start, end, paragraph: p_idx }); }
        };
        let (mut seg_start, mut depth) = (p_start, 0usize);
        let mut iter = text[p_start..p_end].char_indices().peekable();
        while let Some((rel_i, ch)) = iter.next() {
            let abs_i = p_start + rel_i;
            match ch {
                '\n' => { push(seg_start, abs_i); (seg_start, depth) = (abs_i + 1, 0); }
                '（' | '(' | '【' | '[' => depth += 1,
                '）' | ')' | '】' | ']' => depth = depth.saturating_sub(1),
                _ if depth == 0 && (is_hard_terminator(ch) || (ch == '.' && is_ascii_sentence_period(text, abs_i, p_end))) => {
                    let mut end_pos = abs_i + ch.len_utf8();
                    for pred in [is_hard_terminator as fn(char) -> bool, is_trailing_closer] {
                        while let Some(&(nr, nc)) = iter.peek().filter(|&&(_, c)| pred(c)) {
                            iter.next();
                            end_pos = p_start + nr + nc.len_utf8();
                        }
                    }
                    push(seg_start, end_pos);
                    seg_start = end_pos;
                }
                _ => {}
            }
        }
        push(seg_start, p_end);
        sents
    }).collect();
    (paras, by_para)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_hash() {
        assert_eq!(normalize("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalize("纯中文\n换行"), "纯中文\n换行");
        assert_eq!(
            sha256_hex("abc").0,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn split_sentences_cjk_and_abbreviations() {
        let text = "Dr. Smith measured 3.14 kg. Next sentence!\n\n第一句（含括号。）结尾。第二句？\n换行句";
        let (paras, groups) = split_sentences(text);
        assert_eq!(paras.len(), 2);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(&text[groups[0][0].start..groups[0][0].end], "Dr. Smith measured 3.14 kg.");
        assert_eq!(&text[groups[0][1].start..groups[0][1].end], "Next sentence!");
        assert_eq!(groups[1].len(), 3);
        assert_eq!(&text[groups[1][0].start..groups[1][0].end], "第一句（含括号。）结尾。");
        assert_eq!(&text[groups[1][1].start..groups[1][1].end], "第二句？");
        assert_eq!(&text[groups[1][2].start..groups[1][2].end], "换行句");
    }
}
