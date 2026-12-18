// SPDX-License-Identifier: GPL-3.0-or-later
use crossterm::style::Color;
use regex::{Regex, RegexBuilder};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Rule {
    pub start: Regex,
    pub end: Option<Regex>,
    pub foreground: Color,
}
#[derive(Clone, Debug)]
pub struct Syntax {
    pub name: String,
    pub files: Vec<Regex>,
    pub headers: Vec<Regex>,
    pub comment: String,
    pub linter: Option<String>,
    pub formatter: Option<String>,
    pub rules: Vec<Rule>,
}

pub fn pattern(s: &str, insensitive: bool) -> Result<Regex, regex::Error> {
    // Nano uses POSIX word-boundary escapes; Rust regex has Unicode word
    // boundaries instead. Other unsupported POSIX constructs return errors.
    RegexBuilder::new(&s.replace(r"\<", r"\b").replace(r"\>", r"\b"))
        .case_insensitive(insensitive).multi_line(true).build()
}
impl Syntax {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), files: Vec::new(), headers: Vec::new(),
            comment: String::new(), linter:None, formatter:None, rules: Vec::new() }
    }
    pub fn color(&mut self, fg: Color, s: &str, end: Option<&str>, insensitive: bool)
        -> Result<(), regex::Error> {
        self.rules.push(Rule { foreground: fg, start: pattern(s, insensitive)?,
            end: end.map(|e| pattern(e, insensitive)).transpose()? });
        Ok(())
    }
    pub fn paint(&self, chars: &[char]) -> Vec<Color> {
        let text: String = chars.iter().collect();
        let mut offsets: Vec<usize> = text.char_indices().map(|(i,_)| i).collect();
        offsets.push(text.len());
        let mut result = vec![Color::Reset; chars.len()];
        for rule in &self.rules {
            let mut scan = 0;
            while let Some(m) = rule.start.find_at(&text, scan) {
                let end = if let Some(ref ending) = rule.end {
                    ending.find_at(&text, m.end()).map_or(text.len(), |e| e.end())
                } else { m.end() };
                let a = offsets.partition_point(|&i| i < m.start());
                let b = offsets.partition_point(|&i| i < end);
                result[a..b].fill(rule.foreground);
                if end == text.len() { break; }
                scan = if end > m.start() { end } else {
                    end + text[end..].chars().next().map_or(1, |c| c.len_utf8())
                };
            }
        }
        result
    }
}
pub fn color(s: &str) -> Option<Color> {
    Some(match s {
        "normal" => Color::Reset, "black" => Color::Black,
        "red" => Color::DarkRed, "green" => Color::DarkGreen,
        "yellow" => Color::DarkYellow, "blue" => Color::DarkBlue,
        "magenta" => Color::DarkMagenta, "cyan" => Color::DarkCyan, "white" => Color::Grey,
        "brightblack" => Color::DarkGrey, "brightred" => Color::Red,
        "brightgreen" | "lime" => Color::Green, "brightyellow" => Color::Yellow,
        "brightblue" | "lightblue" => Color::Blue, "brightmagenta" | "pink" => Color::Magenta,
        "brightcyan" => Color::Cyan, "brightwhite" => Color::White,
        s if s.starts_with('#') && s.len() == 7 && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) => {
            let n = u32::from_str_radix(&s[1..], 16).ok()?;
            Color::Rgb { r: (n >> 16) as u8, g: (n >> 8) as u8, b: n as u8 }
        }
        _ => return None
    })
}
pub fn choose<'a>(syntaxes: &'a [Syntax], path: Option<&Path>, first: &str, name: Option<&str>) -> Option<&'a Syntax> {
    if let Some(name) = name { return syntaxes.iter().rev().find(|s| s.name == name); }
    let path = path.map(|p| p.to_string_lossy()).unwrap_or_default();
    syntaxes.iter().rev().find(|s| s.files.iter().any(|r| r.is_match(&path))
        || s.headers.iter().any(|r| r.is_match(first)))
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
        s.files.push(pattern(files,false).expect("built-in filename regex"));
        s.comment = marker.into();
        if name == "sh" { s.headers.push(pattern("^#!.*(sh|bash|zsh)",false).unwrap()); }
        if name == "python" { s.headers.push(pattern("^#!.*python",false).unwrap()); }
        s.color(Color::Yellow, &format!(r"\b({keywords})\b"), None, false).unwrap();
        s.color(Color::Magenta, r"\b[0-9]+(\.[0-9]+)?\b", None, false).unwrap();
        s.color(Color::Green, r#""([^"\\\n]|\\.)*"|'([^'\\\n]|\\.)*'"#, None, false).unwrap();
        if marker == "//" { s.color(Color::DarkCyan, r"/\*", Some(r"\*/"), false).unwrap(); }
        if !marker.is_empty() { s.color(Color::DarkCyan, &format!("{}[^\n]*", regex::escape(marker)), None, false).unwrap(); }
        result.push(s);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn highlights_keywords_and_multiline_comments() {
        let syntaxes = builtins();
        let s = choose(&syntaxes, Some(Path::new("main.rs")), "", None).unwrap();
        let text:Vec<_> = "let x = /* é\nfalse */ true".chars().collect();
        let colors = s.paint(&text);
        assert_eq!(colors[0], Color::Yellow);
        assert_eq!(colors[13], Color::DarkCyan);
        assert_eq!(*colors.last().unwrap(), Color::Yellow);
    }
    #[test] fn regex_zero_width_does_not_loop() {
        let mut syntax=Syntax::new("test");
        syntax.color(Color::Red, r"\b", None, false).unwrap();
        assert_eq!(syntax.paint(&['é']).len(),1);
    }
}
