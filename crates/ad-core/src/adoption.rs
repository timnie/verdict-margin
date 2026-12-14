use crate::{docx::ParagraphContext, ByteSpan};

pub(super) fn plain(
    text: &str,
    span: ByteSpan,
    paras: &[(usize, usize)],
    ctx: &ParagraphContext,
) -> bool {
    let Some(p) = span.paragraph else {
        return false;
    };
    let Some(&(start, end)) = paras.get(p) else {
        return false;
    };
    if (start, end) != (span.start, span.end)
        || ctx.plain.as_ref().is_some_and(|set| !set.contains(&p))
    {
        return false;
    }
    let s = span.slice(text);
    (start == 0 || text[..start].ends_with('\n'))
        && (end == text.len() || text[end..].starts_with('\n'))
        && (s.strip_suffix('。').is_some_and(|body| {
            body.chars()
                .all(|c| ('一'..='鿿').contains(&c) || ",:，：".contains(c))
        }) || s.strip_suffix('.').is_some_and(|body| {
            body.starts_with(|c: char| c.is_ascii_uppercase())
                && body.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
                && body.split_whitespace().count() >= 3
        }))
}

pub(super) fn typography(orig: &str, rev: &str) -> bool {
    let han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let mut out = String::new();
    let mut chars = orig.chars().peekable();
    while let Some(c) = chars.next() {
        let prev = out.chars().next_back();
        if c == ' ' && prev.is_some_and(|p| p.is_ascii_alphabetic()) {
            let mut n = 1;
            while chars.next_if_eq(&' ').is_some() {
                n += 1;
            }
            if chars.peek().is_some_and(char::is_ascii_alphabetic) {
                n = 1;
            }
            out.extend(std::iter::repeat_n(' ', n));
        } else if prev.is_some_and(han) && chars.peek().copied().is_some_and(han) {
            out.push(match c {
                ',' => '，',
                ':' => '：',
                _ => c,
            });
        } else {
            out.push(c);
        }
    }
    orig != rev && out == rev
}
