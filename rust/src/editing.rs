// SPDX-License-Identifier: GPL-3.0-or-later
use crate::buffer::Buffer;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

pub fn columns(text: &[char], tab: usize) -> usize {
    text.iter().fold(0, |n, &c| n + if c == '\t' { tab - n % tab }
        else if c.is_ascii_control() { 2 } else { c.width().unwrap_or(0) })
}

// Hard wrap the current line only, preferring a whitespace boundary. Do not
// split an unbreakable word or modify leading indentation.
pub fn wrap_line(b: &mut Buffer, limit: usize, tab: usize) {
    let start = b.line_start(b.cursor);
    let end = b.line_end(b.cursor);
    let line = &b.text[start..end];
    if columns(line, tab) <= limit { return; }
    let indent: Vec<char> = line.iter().take_while(|c| c.is_whitespace()).copied().collect();
    let mut split = None;
    let mut col=columns(&indent,tab);
    for i in indent.len()..line.len() {
        if col > limit { break; }
        if line[i].is_whitespace() && i > indent.len() && !line[i-1].is_whitespace() { split = Some(i); }
        col+=if line[i]=='\t'{tab-col%tab}else if line[i].is_ascii_control(){2}else{line[i].width().unwrap_or(0)};
    }
    let Some(i) = split else { return };
    let mut j = i;
    while j < line.len() && line[j].is_whitespace() { j += 1; }
    if j == line.len() || start+j > b.cursor { return; }
    let old = b.cursor;
    let mut inserted = vec!['\n'];
    inserted.extend(indent);
    let n = inserted.len();
    b.replace(start+i..start+j, inserted);
    b.move_to(old - (j-i) + n);
}

fn paragraph(b: &Buffer) -> Range<usize> {
    if let Some(r) = b.selection() { return r; }
    let mut start = b.line_start(b.cursor);
    let mut end = b.line_end(b.cursor);
    while start > 0 {
        let prev = b.line_start(start-1);
        if b.text[prev..start-1].iter().all(|c| c.is_whitespace()) { break; }
        start = prev;
    }
    while end < b.text.len() {
        let next = b.line_end(end+1);
        if b.text[end+1..next].iter().all(|c| c.is_whitespace()) { break; }
        end = next;
    }
    start..end
}

pub fn justify(b: &mut Buffer, limit: usize, tab: usize) {
    let r = paragraph(b);
    let text: String = b.text[r.clone()].iter().collect();
    if text.trim().is_empty() { return; }
    let indent: String = text.chars().take_while(|&c| c == ' ' || c == '\t').collect();
    let mut line = indent.clone();
    let mut out = String::new();
    for word in text.split_whitespace() {
        let extra = usize::from(line != indent);
        let w = columns(&line.chars().collect::<Vec<_>>(), tab);
        let ww = columns(&word.chars().collect::<Vec<_>>(), tab);
        if extra != 0 && w + extra + ww > limit {
            out.push_str(&line); out.push('\n'); line = indent.clone();
        }
        if line != indent { line.push(' '); }
        line.push_str(word);
    }
    out.push_str(&line);
    b.replace(r, out.chars().collect());
}

pub fn toggle_comment(b: &mut Buffer, marker: &str) {
    if marker.is_empty() { return; }
    let (prefix,suffix)=marker.split_once('|').unwrap_or((marker,""));
    if prefix.is_empty() && suffix.is_empty(){return}
    let r = b.selection().unwrap_or(b.cursor..b.cursor);
    let start = b.line_start(r.start);
    let last = if r.end > r.start && b.text.get(r.end-1) == Some(&'\n') { r.end-1 } else { r.end };
    let end = b.line_end(last);
    let text: String = b.text[start..end].iter().collect();
    let remove = text.lines().filter(|s| !s.trim().is_empty()).all(|s|{
        let rest=s.trim_start_matches([' ','\t']);
        rest.starts_with(prefix) && rest.ends_with(suffix) && rest.len()>=prefix.len()+suffix.len()
    });
    let separator=if prefix.ends_with(char::is_whitespace)||prefix.is_empty(){""}else{" "};
    let tail_separator=if suffix.starts_with(char::is_whitespace)||suffix.is_empty(){""}else{" "};
    let result = text.split('\n').map(|line| {
        let rest = line.trim_start_matches([' ', '\t']);
        if rest.is_empty() { return line.to_owned(); }
        let indent = &line[..line.len()-rest.len()];
        if remove {
            let inner=&rest[prefix.len()..rest.len()-suffix.len()];
            let inner=inner.strip_prefix(separator).unwrap_or(inner);
            let inner=inner.strip_suffix(tail_separator).unwrap_or(inner);
            format!("{indent}{inner}")
        } else { format!("{indent}{prefix}{separator}{rest}{tail_separator}{suffix}") }
    }).collect::<Vec<_>>().join("\n");
    b.replace(start..end, result.chars().collect());
}

pub fn complete_candidates(b:&Buffer)->Option<(Range<usize>,Vec<String>)>{
    fn word(c: char) -> bool { c.is_alphanumeric() || c == '_' }
    let end=b.cursor;let mut start=end;
    while start>0 && word(b.text[start-1]){start-=1}
    let prefix:String=b.text[start..end].iter().collect();
    if prefix.is_empty(){return None}
    let text=b.string();let mut seen=std::collections::HashSet::new();
    let choices=text.split(|c:char|!word(c)).filter(|s|s.starts_with(&prefix)&&s.len()>prefix.len())
        .filter(|s|seen.insert(*s)).take(100).map(str::to_owned).collect::<Vec<_>>();
    if choices.is_empty(){None}else{Some((start..end,choices))}
}
#[cfg(test)]
pub fn complete_word(b:&mut Buffer)->bool{
    if let Some((r,choices))=complete_candidates(b){b.replace(r,choices[0].chars().collect());true}else{false}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn paired_comments_preserve_indentation(){
        let mut b=Buffer::from_text("  <p>test</p>");
        toggle_comment(&mut b,"<!--|-->");assert_eq!(b.string(),"  <!-- <p>test</p> -->");
        toggle_comment(&mut b,"<!--|-->");assert_eq!(b.string(),"  <p>test</p>");
    }
    #[test] fn distinct_completion_choices(){
        let mut b=Buffer::from_text("alpha alpine alpha al");b.move_to(b.text.len());
        let (_,choices)=complete_candidates(&b).unwrap();assert_eq!(choices,vec!["alpha","alpine"]);
    }
    #[test] fn comment_selection_roundtrip() {
        let mut b = Buffer::from_text("  one\n  two\nthree");
        b.mark = Some(0); b.move_to(12);
        toggle_comment(&mut b, "//");
        assert_eq!(b.string(), "  // one\n  // two\nthree");
        b.undo(); assert_eq!(b.string(), "  one\n  two\nthree");
        b.mark = Some(0); b.move_to(12);
        toggle_comment(&mut b, "//");
        b.mark = Some(0); b.move_to(b.line_end(b.line_end(0)+1));
        toggle_comment(&mut b, "//");
        assert_eq!(b.string(), "  one\n  two\nthree");
    }
    #[test] fn wraps_and_justifies() {
        let mut b = Buffer::from_text("one two three");
        b.move_to(b.text.len()); wrap_line(&mut b, 8, 8);
        assert_eq!(b.string(), "one two\nthree");
        justify(&mut b, 20, 8); assert_eq!(b.string(), "one two three");
    }
    #[test] fn completion_uses_buffer_words() {
        let mut b = Buffer::from_text("alpha al");
        b.move_to(b.text.len()); assert!(complete_word(&mut b));
        assert_eq!(b.string(), "alpha alpha");
    }
}
