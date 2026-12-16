// SPDX-License-Identifier: AGPL-3.0-or-later
//! Inline images passed over before a page's content is parsed (2026-12-09).
//!
//! lopdf 0.34's content parser (`nom_parser::content`) reads operations until
//! one fails to parse and returns those, dropping the rest unsaid
//! (`strip_nom`). An inline image's data (`BI <dict> ID <bytes> EI`) is raw
//! bytes, so the parse stopped there and every operator after it, the page's
//! text included, was lost: 68 of the 315 pages of the MLA Handbook's 7th
//! edition, an OCR'd scan that draws a one-pixel inline image before each
//! page's text layer, were stored empty and named nowhere. An image bears no
//! text, so each is cut from the content before it is parsed.
//!
//! Its data ends where its dictionary's size says when it has no filter
//! (data may hold the bytes " EI "), and otherwise at the first `EI` with
//! white space before and after, as pdftotext finds it. An image with no
//! such end keeps the content before it and ends there with a mark
//! ([`crate::pdf_marks::INLINE_UNENDED`]) the page's note names.

/// `content` with its inline images cut, or `None` when it has none.
pub fn pass_over(content: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(content.len());
    let (mut from, mut at, mut cut) = (0, 0, false);
    while let Some((start, end)) = token(content, at) {
        at = end;
        if &content[start..end] != b"BI" {
            continue;
        }
        cut = true;
        out.extend_from_slice(&content[from..start]);
        match image_end(content, end) {
            Some(after) => {
                out.push(b' ');
                (from, at) = (after, after);
            }
            None => {
                let mark = crate::pdf_marks::INLINE_UNENDED;
                out.extend_from_slice(format!(" {mark} 0 m f\n").as_bytes());
                return Some(out);
            }
        }
    }
    cut.then(|| {
        out.extend_from_slice(&content[from..]);
        out
    })
}

fn is_white(c: u8) -> bool {
    matches!(c, b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

fn is_delimiter(c: u8) -> bool {
    b"()<>[]{}/%".contains(&c)
}

/// The next token at or after `at`: its start and end. Strings, hex strings
/// and comments are tokens of their own, so a `BI` inside one is not an image.
fn token(s: &[u8], mut at: usize) -> Option<(usize, usize)> {
    while at < s.len() && is_white(s[at]) {
        at += 1;
    }
    let start = at;
    let c = *s.get(at)?;
    let end = match c {
        b'%' => s[at..]
            .iter()
            .position(|&c| c == b'\n' || c == b'\r')
            .map_or(s.len(), |p| at + p),
        b'(' => {
            let (mut depth, mut i) = (0usize, at);
            while i < s.len() {
                match s[i] {
                    b'\\' => i += 1,
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            (i + 1).min(s.len())
        }
        b'<' if s.get(at + 1) == Some(&b'<') => at + 2,
        b'>' if s.get(at + 1) == Some(&b'>') => at + 2,
        b'<' => s[at..]
            .iter()
            .position(|&c| c == b'>')
            .map_or(s.len(), |p| at + p + 1),
        b'[' | b']' | b'{' | b'}' | b')' | b'>' => at + 1,
        _ => {
            let mut i = at + 1;
            while i < s.len() && !is_white(s[i]) && !is_delimiter(s[i]) {
                i += 1;
            }
            i
        }
    };
    Some((start, end))
}

/// Where the image whose dictionary starts at `at` ends, past its `EI`.
fn image_end(s: &[u8], mut at: usize) -> Option<usize> {
    let mut dict: Vec<&[u8]> = Vec::new();
    loop {
        let (start, end) = token(s, at)?;
        at = end;
        if &s[start..end] == b"ID" {
            break;
        }
        dict.push(&s[start..end]);
    }
    // One white-space byte ends `ID`; the data starts after it.
    let data = (at + 1).min(s.len());
    let ei_at = |p: usize| {
        s.get(p..p + 2) == Some(b"EI")
            && s.get(p + 2).is_none_or(|&c| is_white(c) || is_delimiter(c))
    };
    if let Some(size) = unfiltered_size(&dict) {
        let mut p = data.saturating_add(size);
        while p < s.len() && is_white(s[p]) {
            p += 1;
        }
        if ei_at(p) {
            return Some(p + 2);
        }
    }
    (data..s.len())
        .find(|&p| p > 0 && is_white(s[p - 1]) && ei_at(p))
        .map(|p| p + 2)
}

/// The data's length in bytes, from an image dictionary with no filter and a
/// colour space whose components are known.
fn unfiltered_size(dict: &[&[u8]]) -> Option<usize> {
    let value = |keys: &[&[u8]]| {
        dict.iter()
            .position(|t| keys.contains(t))
            .and_then(|i| dict.get(i + 1).copied())
    };
    if value(&[b"/F", b"/Filter"]).is_some() {
        return None;
    }
    let number =
        |keys: &[&[u8]]| -> Option<usize> { std::str::from_utf8(value(keys)?).ok()?.parse().ok() };
    let (w, h) = (number(&[b"/W", b"/Width"])?, number(&[b"/H", b"/Height"])?);
    let mask = value(&[b"/IM", b"/ImageMask"]) == Some(b"true");
    let (bpc, components) = if mask {
        (1, 1)
    } else {
        let space = match value(&[b"/CS", b"/ColorSpace"])? {
            b"[" => dict
                .iter()
                .position(|t| *t == b"[")
                .and_then(|i| dict.get(i + 1).copied())?,
            name => name,
        };
        let components = match space {
            b"/G" | b"/DeviceGray" | b"/I" | b"/Indexed" => 1,
            b"/RGB" | b"/DeviceRGB" => 3,
            b"/CMYK" | b"/DeviceCMYK" => 4,
            _ => return None,
        };
        (number(&[b"/BPC", b"/BitsPerComponent"])?, components)
    };
    let row = w.checked_mul(components)?.checked_mul(bpc)?.div_ceil(8);
    row.checked_mul(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_with_no_inline_image_is_left_alone() {
        assert_eq!(pass_over(b"BT (BI) Tj ET % BI\n/BI 1 d0"), None);
    }

    #[test]
    fn an_image_is_cut_and_what_follows_it_kept() {
        let out = pass_over(b"q BI /W 1 /H 1 /IM true ID \x00 EI Q BT (a) Tj ET").unwrap();
        assert_eq!(out, b"q   Q BT (a) Tj ET");
    }

    #[test]
    fn unfiltered_data_ends_where_its_size_says() {
        let out = pass_over(b"BI /W 5 /H 1 /BPC 8 /CS /G ID  EI \xff EI x").unwrap();
        assert_eq!(out, b"  x");
    }

    #[test]
    fn an_image_with_no_end_ends_the_content_with_a_mark() {
        let out = pass_over(b"(kept) Tj BI /F /DCT ID \xff\xd8").unwrap();
        let mark = crate::pdf_marks::INLINE_UNENDED;
        assert_eq!(out, format!("(kept) Tj  {mark} 0 m f\n").into_bytes());
    }
}
