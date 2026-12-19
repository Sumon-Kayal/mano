// SPDX-License-Identifier: GPL-3.0-or-later
use crossterm::style::Color;
use crate::posix::{Pattern,Subject};
use std::path::Path;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Paint{
    pub fg:Color,
    pub bg:Color,
    pub bold:bool,
    pub italic:bool,
}
impl Default for Paint{
    fn default()->Self{Self{fg:Color::Reset,bg:Color::Reset,bold:false,italic:false}}
}
#[derive(Clone, Debug)]
pub struct Rule {
    pub start: Pattern,
    pub end: Option<Pattern>,
    pub paint: Paint,
}
#[derive(Clone, Debug)]
pub struct Syntax {
    pub name: String,
    pub files: Vec<Pattern>,
    pub headers: Vec<Pattern>,
    pub magic: Vec<Pattern>,
    pub comment: String,
    pub tabgives: Option<String>,
    pub linter: Option<String>,
    pub formatter: Option<String>,
    pub rules: Vec<Rule>,
}

pub fn pattern(s: &str, insensitive: bool) -> Result<Pattern, String> {
    Pattern::new(s,insensitive)
}
impl Syntax {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), files: Vec::new(), headers: Vec::new(), magic:Vec::new(),
            comment: String::new(), tabgives:None, linter:None, formatter:None, rules: Vec::new() }
    }
    pub fn styled(&mut self, paint:Paint,s:&str,end:Option<&str>,insensitive:bool)->Result<(),String>{
        self.rules.push(Rule{paint,start:pattern(s,insensitive)?,end:end.map(|e|pattern(e,insensitive)).transpose()?});Ok(())
    }
    pub fn color(&mut self, fg: Color, s: &str, end: Option<&str>, insensitive: bool)
        -> Result<(), String> {
        self.styled(Paint{fg,..Paint::default()},s,end,insensitive)
    }
    pub fn paint(&self, chars: &[char]) -> Vec<Paint> {
        let text: String = chars.iter().collect();
        let subject=Subject::new(&text);
        let mut offsets: Vec<usize> = text.char_indices().map(|(i,_)| i).collect();
        offsets.push(text.len());
        let mut result = vec![Paint::default(); chars.len()];
        for rule in &self.rules {
            let mut scan = 0;
            while let Ok(Some(m)) = rule.start.find_at(&subject, scan) {
                let m=m.range();
                let end = if let Some(ref ending) = rule.end {
                    match ending.find_at(&subject,m.end){
                        Ok(Some(e))=>e.range().end,
                        Ok(None)=>text.len(),
                        Err(_)=>break,
                    }
                } else { m.end };
                let a = offsets.partition_point(|&i| i < m.start);
                let b = offsets.partition_point(|&i| i < end);
                result[a..b].fill(rule.paint);
                if end == text.len() { break; }
                scan = if end > m.start { end } else {
                    end + text[end..].chars().next().map_or(1, |c| c.len_utf8())
                };
            }
        }
        result
    }
}
pub fn color(s: &str) -> Option<Color> {
    Some(match s {
        ""|"normal" => Color::Reset, "black" => Color::Black,
        "red" => Color::DarkRed, "green" => Color::DarkGreen,
        "yellow" => Color::DarkYellow, "blue" => Color::DarkBlue,
        "magenta" => Color::DarkMagenta, "cyan" => Color::DarkCyan, "white" => Color::Grey,
        "brightblack"|"lightblack"|"grey"|"gray" => Color::DarkGrey,
        "brightred"|"lightred" => Color::Red,
        "brightgreen"|"lightgreen" => Color::Green, "brightyellow"|"lightyellow" => Color::Yellow,
        "brightblue"|"lightblue" => Color::Blue, "brightmagenta"|"lightmagenta" => Color::Magenta,
        "brightcyan"|"lightcyan" => Color::Cyan, "brightwhite"|"lightwhite" => Color::White,
        "pink"=>Color::AnsiValue(204),"purple"=>Color::AnsiValue(163),"mauve"=>Color::AnsiValue(134),
        "lagoon"=>Color::AnsiValue(38),"mint"=>Color::AnsiValue(48),"lime"=>Color::AnsiValue(148),
        "peach"=>Color::AnsiValue(215),"orange"=>Color::AnsiValue(208),"latte"=>Color::AnsiValue(137),
        "rosy"=>Color::AnsiValue(175),"beet"=>Color::AnsiValue(127),"plum"=>Color::AnsiValue(98),
        "sea"=>Color::AnsiValue(32),"sky"=>Color::AnsiValue(111),"slate"=>Color::AnsiValue(66),
        "teal"=>Color::AnsiValue(35),"sage"=>Color::AnsiValue(107),"brown"=>Color::AnsiValue(100),
        "ocher"=>Color::AnsiValue(142),"sand"=>Color::AnsiValue(186),"tawny"=>Color::AnsiValue(136),
        "brick"=>Color::AnsiValue(166),"crimson"=>Color::AnsiValue(161),
        s if s.starts_with('#') && s.len() == 4 && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) => {
            let n=u16::from_str_radix(&s[1..],16).ok()?;
            Color::Rgb{r:((n>>8) as u8)*17,g:(((n>>4)&15) as u8)*17,b:((n&15) as u8)*17}
        }
        s if s.starts_with('#') && s.len() == 7 && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) => {
            let n = u32::from_str_radix(&s[1..], 16).ok()?;
            Color::Rgb { r: (n >> 16) as u8, g: (n >> 8) as u8, b: n as u8 }
        }
        _ => return None
    })
}
pub fn style(s:&str)->Option<Paint>{
    let mut parts=s.split(',').peekable();let mut paint=Paint::default();
    while let Some(flag)=parts.peek().copied(){
        match flag{"bold"=>paint.bold=true,"italic"=>paint.italic=true,_=>break}
        parts.next();
    }
    let fg=parts.next()?;paint.fg=color(fg)?;paint.bold|=fg.starts_with("bright");
    if let Some(bg)=parts.next(){paint.bg=color(bg)?;}
    if parts.next().is_some(){return None}
    Some(paint)
}
pub fn choose<'a>(syntaxes: &'a [Syntax], path: Option<&Path>, first: &str, name: Option<&str>,magic:Option<&str>) -> Option<&'a Syntax> {
    if let Some(name) = name { return syntaxes.iter().rev().find(|s| s.name == name); }
    let path = path.map(|p| p.to_string_lossy()).unwrap_or_default();
    syntaxes.iter().rev().find(|s| s.files.iter().any(|r| r.is_match(&path)))
        .or_else(||syntaxes.iter().rev().find(|s|s.headers.iter().any(|r|r.is_match(first))))
        .or_else(||magic.and_then(|m|syntaxes.iter().rev().find(|s|s.magic.iter().any(|r|r.is_match(m)))))
        .or_else(|| syntaxes.iter().rev().find(|s| s.name == "default"))
}
pub fn builtins() -> Vec<Syntax> {
    let mut result = Vec::new();
    for (name, files, marker, keywords) in [
        ("rust", r"\.rs$", "//", "as|async|await|break|const|crate|continue|dyn|else|enum|extern|false|fn|for|if|impl|in|let|loop|match|mod|move|mut|pub|ref|return|self|static|struct|super|trait|true|type|unsafe|use|where|while"),
        ("c", r"\.(c|h|cpp|hpp|cc|cxx)$", "//", "auto|bool|break|case|char|class|const|continue|default|double|else|enum|extern|float|for|if|int|long|namespace|return|short|static|struct|switch|typedef|union|unsigned|void|while"),
        ("python", r"\.py$", "#", "and|as|assert|async|await|break|class|continue|def|del|elif|else|except|False|finally|for|from|if|import|in|is|lambda|None|not|or|pass|raise|return|True|try|while|with|yield"),
        ("sh", r"\.(sh|bash|zsh)$", "#", "case|do|done|elif|else|esac|fi|for|function|if|in|then|until|while"),
        ("javascript", r"\.(js|ts|jsx|tsx)$", "//", "async|await|break|class|const|else|export|false|for|function|if|import|let|new|null|return|true|var|while"),
        ("json", r"\.json$", "", "true|false|null"),
        ("yaml", r"\.ya?ml$", "#", "true|false|null"),
        ("toml", r"\.toml$", "#", "true|false"),
    ] {
        let mut s = Syntax::new(name);
        let Ok(file)=pattern(files,false)else{continue};s.files.push(file);
        s.comment = marker.into();
        if name == "sh" { if let Ok(p)=pattern("^#!.*(sh|bash|zsh)",false){s.headers.push(p);} }
        if name == "python" { if let Ok(p)=pattern("^#!.*python",false){s.headers.push(p);} }
        s.color(Color::Yellow, &format!(r"\b({keywords})\b"), None, false) .ok();
        s.color(Color::Magenta, r"\b[0-9]+(\.[0-9]+)?\b", None, false) .ok();
        s.color(Color::Green, r#""([^"\\\n]|\\.)*"|'([^'\\\n]|\\.)*'"#, None, false) .ok();
        if marker == "//" { s.color(Color::DarkCyan, r"/\*", Some(r"\*/"), false) .ok(); }
        if !marker.is_empty() { s.color(Color::DarkCyan, &format!("{}[^\n]*", regex::escape(marker)), None, false) .ok(); }
        result.push(s);
    }
    result
}
pub fn bundled()->&'static [(&'static str,&'static str)]{&[
    ("syntax/asm.manorc",include_str!("../../syntax/asm.manorc")),
    ("syntax/autoconf.manorc",include_str!("../../syntax/autoconf.manorc")),
    ("syntax/awk.manorc",include_str!("../../syntax/awk.manorc")),
    ("syntax/c.manorc",include_str!("../../syntax/c.manorc")),
    ("syntax/changelog.manorc",include_str!("../../syntax/changelog.manorc")),
    ("syntax/cmake.manorc",include_str!("../../syntax/cmake.manorc")),
    ("syntax/css.manorc",include_str!("../../syntax/css.manorc")),
    ("syntax/default.manorc",include_str!("../../syntax/default.manorc")),
    ("syntax/email.manorc",include_str!("../../syntax/email.manorc")),
    ("syntax/extra/ada.manorc",include_str!("../../syntax/extra/ada.manorc")),
    ("syntax/extra/fortran.manorc",include_str!("../../syntax/extra/fortran.manorc")),
    ("syntax/extra/haskell.manorc",include_str!("../../syntax/extra/haskell.manorc")),
    ("syntax/extra/povray.manorc",include_str!("../../syntax/extra/povray.manorc")),
    ("syntax/extra/spec.manorc",include_str!("../../syntax/extra/spec.manorc")),
    ("syntax/go.manorc",include_str!("../../syntax/go.manorc")),
    ("syntax/groff.manorc",include_str!("../../syntax/groff.manorc")),
    ("syntax/guile.manorc",include_str!("../../syntax/guile.manorc")),
    ("syntax/html.manorc",include_str!("../../syntax/html.manorc")),
    ("syntax/java.manorc",include_str!("../../syntax/java.manorc")),
    ("syntax/javascript.manorc",include_str!("../../syntax/javascript.manorc")),
    ("syntax/json.manorc",include_str!("../../syntax/json.manorc")),
    ("syntax/lua.manorc",include_str!("../../syntax/lua.manorc")),
    ("syntax/makefile.manorc",include_str!("../../syntax/makefile.manorc")),
    ("syntax/man.manorc",include_str!("../../syntax/man.manorc")),
    ("syntax/manohelp.manorc",include_str!("../../syntax/manohelp.manorc")),
    ("syntax/manorc.manorc",include_str!("../../syntax/manorc.manorc")),
    ("syntax/markdown.manorc",include_str!("../../syntax/markdown.manorc")),
    ("syntax/nftables.manorc",include_str!("../../syntax/nftables.manorc")),
    ("syntax/objc.manorc",include_str!("../../syntax/objc.manorc")),
    ("syntax/ocaml.manorc",include_str!("../../syntax/ocaml.manorc")),
    ("syntax/patch.manorc",include_str!("../../syntax/patch.manorc")),
    ("syntax/perl.manorc",include_str!("../../syntax/perl.manorc")),
    ("syntax/php.manorc",include_str!("../../syntax/php.manorc")),
    ("syntax/po.manorc",include_str!("../../syntax/po.manorc")),
    ("syntax/python.manorc",include_str!("../../syntax/python.manorc")),
    ("syntax/ruby.manorc",include_str!("../../syntax/ruby.manorc")),
    ("syntax/rust.manorc",include_str!("../../syntax/rust.manorc")),
    ("syntax/sh.manorc",include_str!("../../syntax/sh.manorc")),
    ("syntax/sql.manorc",include_str!("../../syntax/sql.manorc")),
    ("syntax/tcl.manorc",include_str!("../../syntax/tcl.manorc")),
    ("syntax/tex.manorc",include_str!("../../syntax/tex.manorc")),
    ("syntax/texinfo.manorc",include_str!("../../syntax/texinfo.manorc")),
    ("syntax/xml.manorc",include_str!("../../syntax/xml.manorc")),
    ("syntax/yaml.manorc",include_str!("../../syntax/yaml.manorc")),
]}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn highlights_keywords_and_multiline_comments() {
        let mut s=Syntax::new("test");
        s.color(Color::Yellow,r"\<(let|true|false)\>",None,false).unwrap();
        s.color(Color::DarkCyan,r"/\*",Some(r"\*/"),false).unwrap();
        let text:Vec<_> = "let x = /* é\nfalse */ true".chars().collect();
        let colors=s.paint(&text);
        assert_eq!(colors[0].fg,Color::Yellow);assert_eq!(colors[13].fg,Color::DarkCyan);
        assert_eq!(colors.last().unwrap().fg,Color::Yellow);
    }
    #[test] fn compound_colors_and_empty_match(){
        let style=style("bold,italic,#0a4,red").unwrap();
        assert!(style.bold && style.italic);assert_eq!(style.fg,Color::Rgb{r:0,g:170,b:68});
        assert_eq!(style.bg,Color::DarkRed);
        let mut s=Syntax::new("test");s.styled(style,"^",None,false).unwrap();
        assert_eq!(s.paint(&['é']).len(),1);
    }
}
