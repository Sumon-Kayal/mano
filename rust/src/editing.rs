// SPDX-License-Identifier: GPL-3.0-or-later
use crate::buffer::Buffer;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

pub fn columns(text: &[char], tab: usize) -> usize {
    text.iter().fold(0, |n, &c| n + if c == '\t' { tab - n % tab }
        else if c.is_ascii_control() { 2 } else { c.width().unwrap_or(0) })
}

fn blank(c:char)->bool{matches!(c,' '|'\t')}
fn quote_len(line:&str,quote:Option<&crate::posix::Pattern>)->usize{
    quote.and_then(|p|p.find_at(&crate::posix::Subject::new(line),0).ok().flatten())
        .map(|m|m.range()).filter(|r|r.start==0).map_or(0,|r|r.end)
}
fn leading(line:&str,quote:Option<&crate::posix::Pattern>)->usize{
    let q=quote_len(line,quote);q+line[q..].chars().take_while(|&c|blank(c)).map(char::len_utf8).sum::<usize>()
}
// Preserve the separator at the end of the first line unless trimblanks is enabled.
pub fn wrap_line(b:&mut Buffer,limit:usize,tab:usize,trim:bool,quote:Option<&crate::posix::Pattern>){
    let start=b.line_start(b.cursor);let end=b.line_end(b.cursor);
    let line=&b.text[start..end];
    if columns(line,tab)<=limit{return}
    let text:String=line.iter().collect();
    let indent:Vec<char>=text[..leading(&text,quote)].chars().collect();
    let mut split=None;let mut col=columns(&indent,tab);
    for i in indent.len()..line.len(){
        if col>limit{break}
        if blank(line[i])&&i>indent.len()&&!blank(line[i-1]){split=Some(i)}
        col+=if line[i]=='\t'{tab-col%tab}else if line[i].is_ascii_control(){2}else{line[i].width().unwrap_or(0)};
    }
    let Some(i)=split else{return};
    let mut j=i;while j<line.len()&&blank(line[j]){j+=1}
    if j==line.len()||start+j>b.cursor{return}
    let old=b.cursor;let cut=if trim{i}else{j};
    let mut inserted=vec!['\n'];inserted.extend(indent);
    let n=inserted.len();b.replace(start+cut..start+j,inserted);
    b.move_to(old-(j-cut)+n);
}
fn line_text(b:&Buffer,start:usize,end:usize)->String{b.text[start..end].iter().collect()}
fn same_paragraph(a:&str,b:&str,book:bool,quote:Option<&crate::posix::Pattern>)->bool{
    let qa=quote_len(a,quote);let qb=quote_len(b,quote);
    !a[qa..].trim().is_empty() && !b[qb..].trim().is_empty()
        && a[..qa]==b[..qb] && !(book&&b[qb..].starts_with([' ','\t']))
}
fn paragraph(b:&Buffer,book:bool,quote:Option<&crate::posix::Pattern>)->Range<usize>{
    if let Some(r)=b.selection(){return r}
    let mut start=b.line_start(b.cursor);let mut end=b.line_end(b.cursor);
    while start>0{
        let prev=b.line_start(start-1);
        if !same_paragraph(&line_text(b,prev,start-1),&line_text(b,start,b.line_end(start)),book,quote){break}
        start=prev;
    }
    while end<b.text.len(){
        let next=b.line_end(end+1);let prev=b.line_start(end);
        if !same_paragraph(&line_text(b,prev,end),&line_text(b,end+1,next),book,quote){break}
        end=next;
    }
    start..end
}
fn sentence_end(word:&str,punct:&str,brackets:&str)->bool{
    let mut chars=word.chars().rev();
    match chars.next(){
        Some(c) if brackets.contains(c)=>chars.next().is_some_and(|p|punct.contains(p)),
        Some(c)=>punct.contains(c),
        None=>false
    }
}
fn reflow(lines:&[&str],limit:usize,tab:usize,trim:bool,quote:Option<&crate::posix::Pattern>,punct:&str,brackets:&str)->String{
    let first=lines[0];let prefix=&first[..leading(first,quote)];
    if lines.iter().all(|s|s[quote_len(s,quote)..].trim().is_empty()){return lines.join("\n")}
    let source=lines.iter().map(|s|&s[leading(s,quote)..]).collect::<Vec<_>>().join(" ");
    let mut chars=source.chars().peekable();let mut previous=String::new();
    let mut line=prefix.to_owned();let mut out=String::new();
    while chars.peek().is_some(){
        let mut blanks=0;
        while chars.peek().is_some_and(|c|c.is_whitespace()){chars.next();blanks+=1;}
        let mut word=String::new();
        while chars.peek().is_some_and(|c|!c.is_whitespace()){word.push(chars.next().unwrap());}
        if word.is_empty(){break}
        let gap=if line==prefix{0}else if blanks>=2&&sentence_end(&previous,punct,brackets){2}else{1};
        if gap!=0&&columns(&line.chars().collect::<Vec<_>>(),tab)+gap+columns(&word.chars().collect::<Vec<_>>(),tab)>limit{
            out.push_str(&line);if !trim{out.push_str(&" ".repeat(gap))}out.push('\n');line=prefix.to_owned();
        }else{line.push_str(&" ".repeat(gap));}
        line.push_str(&word);previous=word;
    }
    out.push_str(&line);out
}
pub fn justify(b:&mut Buffer,limit:usize,tab:usize,trim:bool,book:bool,quote:Option<&crate::posix::Pattern>,punct:&str,brackets:&str){
    let r=paragraph(b,book,quote);
    justify_range(b,r,limit,tab,trim,book,quote,punct,brackets);
}
pub fn full_justify(b:&mut Buffer,limit:usize,tab:usize,trim:bool,book:bool,quote:Option<&crate::posix::Pattern>,punct:&str,brackets:&str){
    let end=b.text.len();justify_range(b,0..end,limit,tab,trim,book,quote,punct,brackets);
}
fn justify_range(b:&mut Buffer,r:Range<usize>,limit:usize,tab:usize,trim:bool,book:bool,quote:Option<&crate::posix::Pattern>,punct:&str,brackets:&str){
    let text=line_text(b,r.start,r.end);
    if text.trim().is_empty(){return}
    let lines=text.split('\n').collect::<Vec<_>>();let mut groups=Vec::new();let mut start=0;
    for i in 1..lines.len(){
        if !same_paragraph(lines[i-1],lines[i],book,quote){
            groups.push(reflow(&lines[start..i],limit,tab,trim,quote,punct,brackets));start=i;
        }
    }
    groups.push(reflow(&lines[start..],limit,tab,trim,quote,punct,brackets));
    b.replace(r,groups.join("\n").chars().collect());
}

// Paragraph movement follows the same quote, indentation and blank-line
// boundaries as justification. It does not consume or modify marked text.
pub fn paragraph_position(b:&Buffer,backwards:bool,book:bool,quote:Option<&crate::posix::Pattern>)->usize{
    let lines=b.lines();let mut row=b.location().0;
    let text=|r:usize|line_text(b,lines[r].start,lines[r].end);
    if backwards{
        row=row.saturating_sub(1);
        while row>0&&text(row)[quote_len(&text(row),quote)..].trim().is_empty(){row-=1;}
        while row>0&&same_paragraph(&text(row-1),&text(row),book,quote){row-=1;}
        lines[row].start
    }else{
        while row+1<lines.len()&&text(row)[quote_len(&text(row),quote)..].trim().is_empty(){row+=1;}
        while row+1<lines.len()&&same_paragraph(&text(row),&text(row+1),book,quote){row+=1;}
        lines.get(row+1).map_or(b.text.len(),|r|r.start)
    }
}
pub fn block_position(b:&Buffer,backwards:bool)->usize{
    let lines=b.lines();let mut row=b.location().0;
    let blank=|r:usize|b.text[lines[r].clone()].iter().all(|c|c.is_whitespace());
    if backwards{
        let mut seen=false;
        while row>0&&(!seen||!blank(row)){row-=1;seen|=!blank(row);}
        if seen&&blank(row)&&row+1<lines.len(){row+=1;}
    }else{
        let mut seen=blank(row);
        while row+1<lines.len()&&(!seen||blank(row)){row+=1;seen|=blank(row);}
    }
    lines[row].start
}

// Indent all marked lines (including the endpoint's line) in one undo
// transaction. Empty lines remain empty; the selection keeps its direction.
pub fn indent_lines(b:&mut Buffer,indent:&str,custom:bool,tab:usize,remove:bool){
    let range=b.selection().unwrap_or(b.cursor..b.cursor);
    let first=b.line_start(range.start);let last=b.line_start(range.end);
    let prefix:Vec<char>=indent.chars().collect();
    if prefix.is_empty()||prefix.contains(&'\n'){return}
    let mut changes=Vec::new();
    for line in b.lines().iter().filter(|line|line.start>=first&&line.start<=last&&!line.is_empty()){
        if remove{
            let text=&b.text[line.clone()];
            let n=if custom&&text.starts_with(&prefix){prefix.len()}else{
                let spaces=text.iter().take(tab).take_while(|&&c|c==' ').count();
                spaces+usize::from(spaces<tab&&text.get(spaces)==Some(&'\t'))
            };
            if n>0{changes.push((line.start..line.start+n,Vec::new()));}
        }else{changes.push((line.start..line.start,prefix.clone()));}
    }
    if changes.is_empty(){return}
    let map=|p:usize|{
        let mut adjusted=p;
        for (r,inserted) in &changes{
            if p>r.start{
                if p>=r.end{adjusted=adjusted-r.len()+inserted.len();}
                else{adjusted-=p-r.start;}
            }
        }
        adjusted
    };
    let cursor=map(b.cursor);let mark=b.mark.map(map);
    b.replace_many(changes);b.edit_positions(cursor,mark);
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
    #[test] fn indent_preserves_mark_and_undo(){
        let mut b=Buffer::from_text("one\n\n  two\nthree");
        b.mark=Some(0);b.goto(2,3);
        let cursor=b.cursor;
        indent_lines(&mut b,"    ",false,4,false);
        assert_eq!(b.string(),"    one\n\n      two\nthree");
        assert_eq!(b.mark,Some(0));assert_eq!(b.cursor,cursor+8);
        indent_lines(&mut b,"    ",false,4,true);
        assert_eq!(b.string(),"one\n\n  two\nthree");assert_eq!(b.cursor,cursor);
        b.undo();assert_eq!(b.string(),"    one\n\n      two\nthree");
        b.undo();assert_eq!(b.string(),"one\n\n  two\nthree");
        let mut b=Buffer::from_text("  \ta\n\tb\n c");
        b.mark=Some(b.text.len());indent_lines(&mut b,"\t",false,4,true);
        assert_eq!(b.string(),"a\nb\nc");assert_eq!(b.mark,Some(b.text.len()));
    }
    #[test] fn sentence_spacing_and_navigation(){
        let mut b=Buffer::from_text("One!   Two?  Three.  Last");
        full_justify(&mut b,100,8,true,false,None,"!","");
        assert_eq!(b.string(),"One!  Two? Three. Last");
        let mut b=Buffer::from_text("One!]   Two.    End");
        full_justify(&mut b,100,8,true,false,None,"!.?","]");
        assert_eq!(b.string(),"One!]  Two.  End");
        let mut b=Buffer::from_text("one\ntwo\n\nthree\nfour");
        b.goto(1,0);assert_eq!(block_position(&b,true),0);assert_eq!(block_position(&b,false),9);
        assert_eq!(paragraph_position(&b,false,false,None),8);
        b.goto(4,0);assert_eq!(paragraph_position(&b,true,false,None),9);
    }
    #[test] fn full_justify_preserves_paragraph_breaks(){
        let mut b=Buffer::from_text("one two\nthree\n\nfour five\nsix\n");
        full_justify(&mut b,40,8,true,false,None,"!.?","\"')>]}");
        assert_eq!(b.string(),"one two three\n\nfour five six\n");
        b.undo();assert_eq!(b.string(),"one two\nthree\n\nfour five\nsix\n");
    }
    #[test] fn quote_bookstyle_and_trim_options(){
        let quote=crate::posix::Pattern::new("^>+",false).unwrap();
        let mut b=Buffer::from_text("> one two three");
        b.move_to(b.text.len());wrap_line(&mut b,10,8,false,Some(&quote));
        assert_eq!(b.string(),"> one two \n> three");
        b.move_to(0);justify(&mut b,10,8,true,false,Some(&quote),"!.?","\"')>]}");assert_eq!(b.string(),"> one two\n> three");
        let mut b=Buffer::from_text("first line\n  next\ncontinued");
        b.goto(1,0);justify(&mut b,40,8,true,true,None,"!.?","\"')>]}");
        assert_eq!(b.string(),"first line\n  next continued");
    }
    #[test] fn wraps_and_justifies() {
        let mut b = Buffer::from_text("one two three");
        b.move_to(b.text.len()); wrap_line(&mut b, 8, 8,true,None);
        assert_eq!(b.string(), "one two\nthree");
        justify(&mut b, 20, 8,true,false,None,"!.?","\"')>]}"); assert_eq!(b.string(), "one two three");
    }
    #[test] fn completion_uses_buffer_words() {
        let mut b = Buffer::from_text("alpha al");
        b.move_to(b.text.len()); assert!(complete_word(&mut b));
        assert_eq!(b.string(), "alpha alpha");
    }
}
