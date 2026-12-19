// SPDX-License-Identifier: GPL-3.0-or-later
use crate::syntax::{self, Syntax};
use std::{collections::{HashMap,HashSet},env,fs,io,path::{Path,PathBuf}};
use unicode_width::UnicodeWidthChar;

#[derive(Clone,Debug)]
pub struct Config {
    pub numbers: bool,
    pub nohelp: bool,
    pub rawsequences: bool,
    pub quickblank: bool,
    pub rebinddelete: bool,
    pub preserve: bool,
    pub zero: bool,
    pub solosidescroll: bool,
    pub modernbindings: bool,
    pub emptyline: bool,
    pub minibar: bool,
    pub indicator: bool,
    pub jumpy: bool,
    pub atblanks: bool,
    pub stateflags: bool,
    pub boldtext: bool,
    pub showcursor: bool,
    pub guidestripe: Option<usize>,
    pub wordbounds: bool,
    pub wordchars: String,
    pub matchbrackets: String,
    pub punct: String,
    pub brackets: String,
    pub whitespacedisplay: bool,
    pub nonewlines: bool,
    pub zap: bool,
    pub whitespace: [char;2],
    pub afterends: bool,
    pub colonparsing: bool,
    pub autoindent: bool,
    pub tabsize: usize,
    pub tabs_to_spaces: bool,
    pub backup: bool,
    pub backupdir: Option<PathBuf>,
    pub operatingdir: Option<PathBuf>,
    pub noread: bool,
    pub trimblanks: bool,
    pub bookstyle: bool,
    pub quotestr: Option<crate::posix::Pattern>,
    pub cat: bool,
    pub view: bool,
    pub softwrap: bool,
    pub hardwrap: bool,
    pub fill: i32,
    pub mouse: bool,
    pub positionlog: bool,
    pub historylog: bool,
    pub locking: bool,
    pub suspend: bool,
    pub smart_home: bool,
    pub read_new_buffer: bool,
    pub cut_from_cursor: bool,
    pub constant_show: bool,
    pub save_on_exit: bool,
    pub no_convert: bool,
    pub unix_output: bool,
    pub speller: Option<String>,
    pub case: bool,
    pub regex: bool,
    pub syntax_name: Option<String>,
    pub magic: bool,
    pub syntaxes: Vec<Syntax>,
    pub bindings: HashMap<String,Option<String>>,
    pub menu_bindings: HashMap<(String,String),Option<String>>,
    pub interface_colors: HashMap<String,syntax::Paint>,
    pub warnings: Vec<String>,
}
impl Default for Config {
    fn default()->Self { let mut cfg=Self {numbers:false,nohelp:false,rawsequences:false,quickblank:false,rebinddelete:false,preserve:false,zero:false,solosidescroll:false,modernbindings:false,emptyline:false,minibar:false,indicator:false,jumpy:false,atblanks:false,stateflags:false,boldtext:false,showcursor:false,guidestripe:None,wordbounds:false,wordchars:String::new(),matchbrackets:"(<[{)>]}".into(),punct:"!.?".into(),brackets:"\"')>]}".into(),whitespacedisplay:false,nonewlines:false,zap:false,whitespace:['»','·'],afterends:false,colonparsing:false,autoindent:false,tabsize:8,tabs_to_spaces:false,
        backup:false,backupdir:None,operatingdir:None,noread:false,trimblanks:false,bookstyle:false,quotestr:None,cat:env::var_os("MANO_NO_CAT_BACKGROUND").is_none(),view:false,
        softwrap:false,hardwrap:false,fill:-8,mouse:false,positionlog:false,historylog:false,
        locking:false,suspend:false,smart_home:false,read_new_buffer:false,cut_from_cursor:false,constant_show:false,save_on_exit:false,no_convert:false,unix_output:false,speller:None,case:false,regex:false,syntax_name:None,magic:false,syntaxes:syntax::builtins(),
        bindings:HashMap::new(),menu_bindings:HashMap::new(),interface_colors:HashMap::new(),warnings:Vec::new()};
        for (name,text) in syntax::bundled(){
            let _=cfg.parse_text(Path::new(name),text,&mut HashSet::new(),0);
        }
        cfg
    }
}

// In nanorc, embedded quote characters are allowed within a quoted regex.
// A quotation followed by whitespace or the end of the line closes a token.
fn tokens(line:&str)->Vec<String> {
    let mut result=Vec::new();
    let mut rest=line.trim_start();
    while !rest.is_empty() {
        if rest.starts_with('#') && (result.is_empty() || rest.as_bytes().get(1).is_none_or(|b|b.is_ascii_whitespace())) {break}
        let mut quoted=false;
        let mut token=String::new();
        let mut end=rest.len();
        for (i,c) in rest.char_indices() {
            if c=='"' {
                if !quoted && (i==0 || token.ends_with('=')) {quoted=true;continue}
                if quoted && rest[i+1..].chars().next().is_none_or(char::is_whitespace) {quoted=false;continue}
            }
            if c.is_whitespace() && !quoted {end=i;break}
            token.push(c);
        }
        result.push(token);
        rest=rest[end..].trim_start();
    }
    result
}

fn command(parts:&[String])->String{
    parts.iter().map(|s|if s.chars().any(|c|c.is_whitespace()||c=='"'||c=='\\'){
        format!("\"{}\"",s.replace('\\',"\\\\").replace('"',"\\\""))
    }else{s.clone()}).collect::<Vec<_>>().join(" ")
}
impl Config {
    pub fn parse_fill(value:&str)->Option<i32>{
        value.parse::<i32>().ok().filter(|n|(-4096..=4096).contains(n))
    }
    // Nonpositive values are offsets from the current terminal width.
    pub fn fill_width(&self,terminal_width:usize)->usize{
        if self.fill>0{self.fill as usize}
        else{terminal_width.saturating_sub(self.fill.unsigned_abs() as usize)}
    }
    pub fn read(&mut self,path:&Path)->io::Result<()> {
        self.read_inner(path,&mut HashSet::new(),0)
    }
    fn read_inner(&mut self,path:&Path,stack:&mut HashSet<PathBuf>,depth:usize)->io::Result<()> {
        if depth>16 {return Err(io::Error::new(io::ErrorKind::InvalidData,"manorc include depth exceeded"))}
        let canonical=fs::canonicalize(path)?;
        if !stack.insert(canonical.clone()) {return Err(io::Error::new(io::ErrorKind::InvalidData,"manorc include cycle"))}
        let result=self.parse(&canonical,stack,depth);
        stack.remove(&canonical);
        result
    }
    fn parse(&mut self,path:&Path,stack:&mut HashSet<PathBuf>,depth:usize)->io::Result<()> {
        let text=fs::read_to_string(path)?;
        self.parse_text(path,&text,stack,depth)
    }
    fn parse_text(&mut self,path:&Path,text:&str,stack:&mut HashSet<PathBuf>,depth:usize)->io::Result<()> {
        let mut current=None;
        for (idx,line) in text.lines().enumerate() {
            let mut parts=tokens(line);
            let mut target=current;
            if parts.first().is_some_and(|p|p=="extendsyntax") {
                if parts.len()<3 {self.warnings.push(format!("{}:{}: incomplete extendsyntax",path.display(),idx+1));continue}
                target=self.syntaxes.iter().rposition(|s|s.name==parts[1]);
                if target.is_none(){self.warnings.push(format!("{}:{}: unknown syntax {}",path.display(),idx+1,parts[1]));continue}
                if !matches!(parts[2].as_str(),"header"|"magic"|"comment"|"tabgives"|"color"|"icolor"|"linter"|"formatter"){
                    self.warnings.push(format!("{}:{}: invalid extendsyntax directive",path.display(),idx+1));continue
                }
                parts.drain(..2);
            }
            let Some(action)=parts.first().map(String::as_str) else {continue};
            let arg=parts.get(1).map(String::as_str).unwrap_or("");
            let mut warn=None;
            match action {
                "set"|"unset"=>{
                    let enabled=action=="set";
                    match arg {
                        "linenumbers"=>self.numbers=enabled,
                        "nohelp"=>self.nohelp=enabled,
                        "rawsequences"=>self.rawsequences=enabled,
                        "quickblank"=>self.quickblank=enabled,
                        "rebinddelete"=>self.rebinddelete=enabled,
                        "preserve"=>self.preserve=enabled,
                        "zero"=>self.zero=enabled,
                        "solosidescroll"=>self.solosidescroll=enabled,
                        "modernbindings"=>self.modernbindings=enabled,
                        "emptyline"=>self.emptyline=enabled,
                        "minibar"=>self.minibar=enabled,
                        "indicator"=>self.indicator=enabled,
                        "jumpyscrolling"=>self.jumpy=enabled,
                        "atblanks"=>self.atblanks=enabled,
                        "stateflags"=>self.stateflags=enabled,
                        "boldtext"=>self.boldtext=enabled,
                        "showcursor"=>self.showcursor=enabled,
                        "wordbounds"=>self.wordbounds=enabled,
                        "afterends"=>self.afterends=enabled,
                        "colonparsing"=>self.colonparsing=enabled,
                        "wordchars" if enabled=>self.wordchars=parts.get(2).cloned().unwrap_or_default(),
                        "wordchars"=>self.wordchars.clear(),
                        "whitespacedisplay"=>self.whitespacedisplay=enabled,
                        "whitespace" if enabled=>{
                            let chars:Vec<char>=parts.get(2).map(|s|s.chars().collect()).unwrap_or_default();
                            if chars.len()==2 && chars.iter().all(|&c|!c.is_control()&&c.width()==Some(1)){
                                self.whitespace=[chars[0],chars[1]];
                            }else{warn=Some("whitespace requires two single-column characters".into());}
                        }
                        "punct"|"brackets"=>{
                            let default=if arg=="punct"{"!.?"}else{"\"')>]}"};
                            let value=if enabled{parts.get(2).filter(|s|!s.chars().any(|c|c.is_control()||c.is_whitespace())).cloned()}else{Some(default.into())};
                            if let Some(value)=value{if arg=="punct"{self.punct=value}else{self.brackets=value}}
                            else{warn=Some(format!("invalid {arg}"))}
                        }
                        "matchbrackets" if enabled=>{
                            if let Some(value)=parts.get(2).filter(|value|{
                                let chars:Vec<_>=value.chars().collect();
                                !chars.is_empty()&&chars.len()%2==0
                                    &&chars.iter().all(|c|!c.is_whitespace()&&!c.is_control())
                                    &&chars.iter().collect::<HashSet<_>>().len()==chars.len()
                            }){self.matchbrackets=value.clone();}
                            else{warn=Some("invalid matchbrackets".into())}
                        }
                        "guidestripe" if enabled=>{
                            if let Some(n)=parts.get(2).and_then(|x|x.parse::<usize>().ok()).filter(|n|(1..=4096).contains(n)){self.guidestripe=Some(n);}
                            else{warn=Some("invalid guidestripe".into());}
                        }
                        "guidestripe"=>self.guidestripe=None,
                        "autoindent"=>self.autoindent=enabled,
                        "tabstospaces"=>self.tabs_to_spaces=enabled,
                        "backup"=>self.backup=enabled,
                        "backupdir"|"operatingdir"=>{
                            let p=if enabled{parts.get(2).filter(|p|!p.is_empty()).map(|p|crate::storage::expand(p))}else{None};
                            if enabled && p.is_none(){warn=Some(format!("missing {arg} directory"));}
                            if arg=="backupdir"{self.backupdir=p}else{self.operatingdir=p}
                        }
                        "noread"=>self.noread=enabled,
                        "trimblanks"=>self.trimblanks=enabled,
                        "bookstyle"=>self.bookstyle=enabled,
                        "quotestr"=>{
                            if !enabled{self.quotestr=None}
                            else if let Some(p)=parts.get(2){match crate::posix::Pattern::new(p,false){Ok(p)=>self.quotestr=Some(p),Err(e)=>warn=Some(format!("invalid quotestr: {e}"))}}
                            else{warn=Some("missing quotestr regex".into());}
                        }
                        "view"=>self.view=enabled,
                        "softwrap"=>self.softwrap=enabled,
                        "breaklonglines"=>self.hardwrap=enabled,
                        "mouse"=>self.mouse=enabled,
                        "magic"=>self.magic=enabled,
                        "positionlog"=>self.positionlog=enabled,
                        "historylog"=>self.historylog=enabled,
                        "locking"=>self.locking=enabled,
                        "suspendable"=>self.suspend=enabled,
                        "smarthome"=>self.smart_home=enabled,
                        "newbuffer"|"multibuffer"=>self.read_new_buffer=enabled,
                        "cutfromcursor"=>self.cut_from_cursor=enabled,
                        "constantshow"=>self.constant_show=enabled,
                        "saveonexit"=>self.save_on_exit=enabled,
                        "noconvert"=>self.no_convert=enabled,
                        "unix"=>self.unix_output=enabled,
                        "nowrap"=>self.hardwrap=!enabled,
                        "arrowcolor"|"errorcolor"|"functioncolor"|"keycolor"|"minicolor"|"numbercolor"|"promptcolor"|"scrollercolor"|"selectedcolor"|"spotlightcolor"|"statuscolor"|"stripecolor"|"titlecolor"=>{
                            if !enabled{self.interface_colors.remove(arg);}
                            else if let Some(paint)=parts.get(2).and_then(|s|syntax::style(s)){self.interface_colors.insert(arg.into(),paint);}
                            else{warn=Some(format!("invalid {arg}"));}
                        }
                        "nonewlines"=>self.nonewlines=enabled,
                        "zap"=>self.zap=enabled,
                        "speller" if enabled=>self.speller=Some(parts[2..].join(" ")),
                        "speller"=>self.speller=None,
                        "casesensitive"=>self.case=enabled,
                        "regexp"=>self.regex=enabled,
                        "tabsize" if enabled=>{
                            let n=parts.get(2).and_then(|x|x.parse::<usize>().ok()).filter(|n|(1..=32).contains(n));
                            if let Some(n)=n {self.tabsize=n}else{warn=Some("invalid tabsize".into())}
                        }
                        "fill" if enabled=>{
                            if let Some(n)=parts.get(2).and_then(|x|Self::parse_fill(x)){self.fill=n}
                            else{warn=Some("invalid fill".into())}
                        }
                        _=>warn=Some(format!("unsupported setting {arg}")),
                    }
                }
                "include"=>{
                    let expanded=crate::storage::expand(arg);
                    let p=if expanded.is_absolute(){expanded}else{path.parent().unwrap_or(Path::new(".")).join(expanded)};
                    let pattern=p.to_string_lossy();
                    match glob::glob(&pattern) {
                        Ok(entries)=>{
                            let mut matched=false;
                            for entry in entries {
                                match entry {
                                    Ok(file)=>{matched=true; if let Err(e)=self.read_inner(&file,stack,depth+1) {self.warnings.push(format!("{}: {e}",file.display()));}},
                                    Err(e)=>self.warnings.push(e.to_string())
                                }
                            }
                            if !matched {warn=Some(format!("no include matched {arg}"))}
                        }
                        Err(e)=>warn=Some(e.to_string())
                    }
                }
                "syntax" if !arg.is_empty()=>{
                    let mut s=Syntax::new(arg);
                    for p in &parts[2..] {
                        match syntax::pattern(p,false) {Ok(r)=>s.files.push(r),Err(e)=>warn=Some(e.to_string())}
                    }
                    self.syntaxes.push(s);current=Some(self.syntaxes.len()-1);
                }
                "header"|"magic"|"comment"|"tabgives"|"color"|"icolor"|"linter"|"formatter"=>{
                    if let Some(s)=target.and_then(|i|self.syntaxes.get_mut(i)) {
                        match action {
                            "header"=>for p in &parts[1..] {match syntax::pattern(p,false){Ok(r)=>s.headers.push(r),Err(e)=>warn=Some(e.to_string())}},
                            "magic"=>for p in &parts[1..]{match syntax::pattern(p,false){Ok(r)=>s.magic.push(r),Err(e)=>warn=Some(e.to_string())}},
                            "comment"=>s.comment=arg.into(),
                            "tabgives"=>s.tabgives=Some(arg.into()),
                            "linter"=>s.linter=Some(command(&parts[1..])),
                            "formatter"=>s.formatter=Some(command(&parts[1..])),
                            _=>{
                                if let Some(paint)=syntax::style(arg) {
                                    let mut i=2;
                                    while i<parts.len() {
                                        let p=&parts[i];
                                        let (start,end)=if let Some(p)=p.strip_prefix("start=") {
                                            i+=1;
                                            let Some(e)=parts.get(i).and_then(|p|p.strip_prefix("end=")) else {warn=Some("missing end= regex".into());break};
                                            (p,Some(e))
                                        }else{(p.as_str(),None)};
                                        if let Err(e)=s.styled(paint,start,end,action=="icolor"){warn=Some(e.to_string())}
                                        i+=1;
                                    }
                                } else {warn=Some(format!("unsupported color {arg}"));}
                            }
                        }
                    }else{warn=Some(format!("{action} without syntax"))}
                }
                "bind" if parts.len()==4=>{
                    let name=&parts[2];let menu=parts[3].as_str();let key=arg.to_ascii_lowercase();
                    let main=matches!(menu,"main"|"all")&&crate::ui::binding_target(name).is_some();
                    let other=if menu=="all"{crate::ui::OTHER_MENUS.iter().any(|m|crate::ui::menu_binding_target(name,m).is_some())}
                        else{crate::ui::menu_binding_target(name,menu).is_some()};
                    if main{self.bindings.insert(key.clone(),Some(name.clone()));}
                    if other{self.menu_bindings.insert((menu.into(),key),Some(name.clone()));}
                    if !main&&!other{warn=Some(format!("unsupported binding function {name} in {menu}"))}
                }
                "unbind" if parts.len()==3=>{
                    let menu=parts[2].as_str();let key=arg.to_ascii_lowercase();
                    if matches!(menu,"main"|"all"){self.bindings.insert(key.clone(),None);}
                    if menu=="all"||crate::ui::OTHER_MENUS.contains(&menu){self.menu_bindings.insert((menu.into(),key),None);}
                    else if menu!="main"{warn=Some(format!("unsupported menu {menu}"))}
                }
                _=>warn=Some(format!("unsupported directive {action}")),
            }
            if let Some(w)=warn {self.warnings.push(format!("{}:{}: {w}",path.display(),idx+1));}
        }
        Ok(())
    }
    pub fn defaults_from_disk(&mut self)->io::Result<()> {
        let system=Path::new("/etc/manorc");
        if system.is_file() {self.read(system)?;}
        let home=env::var_os("HOME").map(PathBuf::from);
        let local=home.as_ref().map(|p|p.join(".manorc"));
        let xdg=env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            .or_else(||home.as_ref().map(|p|p.join(".config")));
        if let Some(p)=local.filter(|p|p.is_file()) {self.read(&p)?;}
        else if let Some(p)=xdg.map(|p|p.join("mano/manorc")).filter(|p|p.is_file()) {self.read(&p)?;}
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn interface_colors_parse_and_unset(){
        let mut c=Config::default();let d=tempfile::tempdir().unwrap();let p=d.path().join("manorc");
        let names=["arrowcolor","errorcolor","functioncolor","keycolor","minicolor","numbercolor","promptcolor","scrollercolor","selectedcolor","spotlightcolor","statuscolor","stripecolor","titlecolor"];
        let mut text=names.iter().map(|name|format!("set {name} bold,red,blue\n")).collect::<String>();
        text.push_str("unset titlecolor\nset statuscolor invalid\n");
        fs::write(&p,text).unwrap();c.read(&p).unwrap();
        assert_eq!(c.interface_colors.len(),12);assert!(!c.interface_colors.contains_key("titlecolor"));
        assert_eq!(c.interface_colors["statuscolor"],syntax::style("bold,red,blue").unwrap());
        assert!(c.warnings.iter().any(|w|w.contains("invalid statuscolor")));
    }
    #[test] fn signed_fill_tracks_terminal_width(){
        let mut c=Config::default();
        assert_eq!(c.fill_width(100),92);
        assert_eq!(c.fill_width(40),32);
        assert_eq!(c.fill_width(4),0);
        c.fill=0;assert_eq!(c.fill_width(40),40);
        c.fill=60;assert_eq!(c.fill_width(40),60);
        assert_eq!(Config::parse_fill("-4096"),Some(-4096));
        assert_eq!(Config::parse_fill("4097"),None);
        assert_eq!(Config::parse_fill("-4097"),None);
        let d=tempfile::tempdir().unwrap();let p=d.path().join("rc");
        fs::write(&p,"set fill -12\n").unwrap();
        c.read(&p).unwrap();assert_eq!(c.fill_width(40),28);
    }
    #[test] fn validates_custom_brackets(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("rc");
        fs::write(&p,"set matchbrackets \"«⌈»⌉\"\nset matchbrackets \"abc\"\n").unwrap();
        let mut c=Config::default();c.read(&p).unwrap();
        assert_eq!(c.matchbrackets,"«⌈»⌉");
        assert!(c.warnings.iter().any(|w|w.contains("invalid matchbrackets")));
    }
    #[test] fn validates_whitespace_markers(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("rc");
        fs::write(&p,"set whitespacedisplay\nset whitespace \">.\"\nset whitespace \"猫.\"\n").unwrap();
        let mut c=Config::default();c.read(&p).unwrap();
        assert!(c.whitespacedisplay);assert_eq!(c.whitespace,['>','.']);
        assert!(c.warnings.iter().any(|w|w.contains("whitespace requires")));
    }
    #[test] fn bundled_syntaxes_and_extension(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("rc");
        fs::write(&p,"extendsyntax rust color bold,#0a4,red \"CUSTOM\"\nextendsyntax rust tabgives \"  \"\n").unwrap();
        let mut c=Config::default();c.read(&p).unwrap();
        let names=c.syntaxes.iter().map(|s|s.name.as_str()).collect::<HashSet<_>>();
        assert!(names.len()>=44);assert!(names.contains("haskell") && names.contains("xml") && names.contains("nftables"));
        let s=c.syntaxes.iter().rev().find(|s|s.name=="rust").unwrap();
        assert_eq!(s.tabgives.as_deref(),Some("  "));
        let color=s.paint(&"CUSTOM".chars().collect::<Vec<_>>())[0];assert!(color.bold);assert_eq!(color.bg,crossterm::style::Color::DarkRed);
        eprintln!("Bundled syntax warnings: {}",c.warnings.len());
    }
    #[test] fn reads_includes_syntax_options_and_bindings() {
        let d=tempfile::tempdir().unwrap();
        fs::write(d.path().join("syntax.rc"),"syntax custom \"\\.demo$\"\ncomment \"//\"\ncolor red \"test words\"\n").unwrap();
        let rc=d.path().join("main.rc");
        fs::write(&rc,"set softwrap\nset fill 60\ninclude \"*.rc2\"\ninclude \"syntax.rc\"\nbind ^Q exit main\nunbind ^X main\n").unwrap();
        let mut c=Config::default();c.read(&rc).unwrap();
        assert!(c.softwrap);assert_eq!(c.fill,60);
        let s=c.syntaxes.iter().find(|s|s.name=="custom").unwrap();
        assert_eq!(s.comment,"//");
        assert_eq!(s.paint(&"test words".chars().collect::<Vec<_>>())[0].fg,crossterm::style::Color::DarkRed);
        assert_eq!(c.bindings.get("^q").unwrap().as_deref(),Some("exit"));
        assert_eq!(c.bindings.get("^x"),Some(&None));
    }
}
