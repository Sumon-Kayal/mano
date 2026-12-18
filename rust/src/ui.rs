// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{buffer::Buffer,config::Config,editing,external,storage,state,syntax};
use crossterm::{
    cursor::{Hide,MoveTo,Show},
    event::{self,DisableBracketedPaste,EnableBracketedPaste,Event,KeyCode,KeyEvent,KeyEventKind,KeyModifiers,DisableMouseCapture,EnableMouseCapture,MouseEvent,MouseEventKind,MouseButton},
    execute,queue,
    style::{Attribute,Color,Print,SetAttribute,SetForegroundColor},
    terminal::{self,Clear,ClearType,EnterAlternateScreen,LeaveAlternateScreen},
};
use regex::{Regex,RegexBuilder};
use std::{io::{self,Stdout,Write},ops::Range,path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}},time::Duration};
use unicode_width::UnicodeWidthChar;

const HELP:&[&str]=&[
    "Mano - experimental native Rust editor",
    "",
    "^G Help        ^X Close / exit     ^O Write out     ^S Save",
    "^F Find        ^B Find backward    M-F/M-B Repeat search",
    "M-R Interactive replace        M-G Go to line,column",
    "^K Cut         M-6 Copy            ^U Paste",
    "M-A Mark       M-U Undo            M-E Redo",
    "^R Insert file M-O Open buffer     M-, / M-. Switch buffers",
    "Arrows Move    Home/End Line       Ctrl-Home/End File",
    "Ctrl-Left/Right Word               PgUp/PgDn Page",
    "M-] Match bracket                  M-N Line numbers",
    "M-C Search case toggle             Alt-/ Regex toggle",
    "M-S Soft wrap  M-J Justify  M-3 Toggle line comment",
    "M-W Complete word  M-Z Toggle anchor  M-P/M-Q Next/previous anchor",
    "M-: Record macro  M-; Replay macro (direct edits only)",
    "File prompts: Tab filename completion, ^T file browser",
    "^T Execute tool  M-L Lint  M-T Format  M-$ Spell list",
    "^Z Suspend (when enabled)",
    "^C Cursor position                 M-D Count words",
    "",
    "The English-only Rust port does not yet support every Nano command.",
    "Press ^X or Esc to return."
];
const CAT:&[&str]=&[
"                  :=++=                 ",
"                 -*#*===                ",
"  ***+=-:   :===++**=--+                ",
"   +####**#*%####**#+-=#-               ",
"    =####*=*%########*+#=               ",
"     *%#*+*%%%%%######%#=               ",
"     *####%%%%%%%######*=               ",
"     %#*%%%%%%*+*%**+++++:              ",
"     %#*%%%%%%%%%%####***:              ",
"     +%%%%%%%%%%%######**               ",
"      #%%%%%%%%%%###***+=               ",
"     *%%%**%%%%%#*+++++**               ",
"     #%%%%#****+++*++*###-              ",
"    :%%%%%%#**+++**######:              ",
"    :%%%%%%%%%%%%%%%####+               ",
"     %%%%%%%%%%%%%%####+                ",
"     =%%%%%%%%%%%%#####                 ",
"      =%%%%%%%%%%#*#%%%%###++=          ",
"       =%%%%%%%%%##%%%%%%%%%%%%%#+++    ",
"        -*%%%%%%%%#%%%%%%%%%%%%%%%%%%-  ",
"           :=====+++++++++###%%#%%%%%=  ",
"                                ::::    "
];
struct Session;
impl Session {
    fn enter(mouse:bool)->io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard=Self;
        execute!(io::stdout(),EnterAlternateScreen,EnableBracketedPaste,Hide)?;
        if mouse {execute!(io::stdout(),EnableMouseCapture)?;}
        Ok(guard)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _=execute!(io::stdout(),SetAttribute(Attribute::Reset),Show,DisableMouseCapture,DisableBracketedPaste,LeaveAlternateScreen);
        let _=terminal::disable_raw_mode();
    }
}
fn cells(c:char,col:usize,tab:usize)->(String,usize) {
    if c=='\t' {let n=tab-col%tab;(" ".repeat(n),n)}
    else if c.is_ascii_control() {
        let s=if c=='\x7f' {"^?".into()} else {format!("^{}",char::from_u32(c as u32+64).unwrap_or('?'))};
        (s,2)
    } else if c.is_control() {("�".into(),1)}
    else {(c.to_string(),c.width().unwrap_or(0))}
}
fn width(text:&[char],tab:usize)->usize {
    text.iter().fold(0,|n,&c|n+cells(c,n,tab).1)
}
fn clip(s:&str,limit:usize)->String {
    let mut out=String::new();let mut n=0;
    for c in s.chars() {let (v,w)=cells(c,n,8);if n+w>limit {break}out.push_str(&v);n+=w;}
    out
}
fn safe_line(out:&mut Stdout,y:u16,s:&str,w:usize,reverse:bool)->io::Result<()> {
    queue!(out,MoveTo(0,y),Clear(ClearType::CurrentLine))?;
    if reverse {queue!(out,SetAttribute(Attribute::Reverse))?;}
    let t=clip(s,w);let n=width(&t.chars().collect::<Vec<_>>(),8);
    queue!(out,Print(t),Print(" ".repeat(w.saturating_sub(n))),SetAttribute(Attribute::Reset))?;
    Ok(())
}
#[derive(Debug)]
struct VisualRow { line: usize, range: Range<usize>, start_col: usize }
fn display_rows(b:&Buffer,lines:&[Range<usize>],avail:usize,tab:usize,soft:bool)->Vec<VisualRow>{
    let mut rows=Vec::new();
    for (line,r) in lines.iter().enumerate(){
        let mut start=r.start;let mut start_col=0;let mut col=0;
        if soft {
            for i in r.clone() {
                let cw=cells(b.text[i],col,tab).1;
                if i>start && col-start_col+cw>avail {
                    rows.push(VisualRow{line,range:start..i,start_col});
                    start=i;start_col=col;
                }
                col+=cw;
            }
        }
        rows.push(VisualRow{line,range:start..r.end,start_col});
        if soft && col-start_col>=avail {
            rows.push(VisualRow{line,range:r.end..r.end,start_col:col});
        }
    }
    rows
}
fn screen_cursor(rows:&[VisualRow],line:usize,cursor:usize)->usize{
    rows.iter().rposition(|r|r.line==line && r.range.start<=cursor).unwrap_or(0)
}
fn file_choices(input:&str)->io::Result<Vec<(PathBuf,bool)>>{
    let p=storage::expand(input);
    let (dir,prefix)=if input.ends_with('/') || input.is_empty() {
        (if input.is_empty(){PathBuf::from(".")}else{p},String::new())
    }else{
        (p.parent().filter(|s|!s.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf(),
            p.file_name().and_then(|s|s.to_str()).unwrap_or("").to_owned())
    };
    let mut choices=Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry=entry?;
        if let Some(name)=entry.file_name().to_str() {
            if name.starts_with(&prefix) && (!name.starts_with('.') || prefix.starts_with('.')) {
                choices.push((entry.path(),entry.path().is_dir()));
            }
        }
    }
    choices.sort_by(|a,b| b.1.cmp(&a.1).then_with(||a.0.cmp(&b.0)));
    Ok(choices)
}
fn key_name(k:KeyEvent)->String {
    let prefix=if k.modifiers.contains(KeyModifiers::CONTROL){"^"}else if k.modifiers.contains(KeyModifiers::ALT){"m-"}else{""};
    let name=match k.code {KeyCode::Char(c)=>c.to_ascii_lowercase().to_string(),KeyCode::F(n)=>format!("f{n}"),
        KeyCode::Home=>"home".into(),KeyCode::End=>"end".into(),KeyCode::Up=>"up".into(),KeyCode::Down=>"down".into(),
        KeyCode::Left=>"left".into(),KeyCode::Right=>"right".into(),_=>String::new()};
    if name.is_empty(){String::new()}else{format!("{prefix}{name}")}
}
pub(crate) fn binding_target(name:&str)->Option<KeyEvent>{
    let (ch,m)=match name {
        "exit"=>('x',KeyModifiers::CONTROL),"help"=>('g',KeyModifiers::CONTROL),
        "writeout"=>('o',KeyModifiers::CONTROL),"savefile"=>('s',KeyModifiers::CONTROL),
        "whereis"=>('f',KeyModifiers::CONTROL),"wherewas"=>('b',KeyModifiers::CONTROL),
        "replace"=>('r',KeyModifiers::ALT),"gotoline"=>('g',KeyModifiers::ALT),
        "cut"=>('k',KeyModifiers::CONTROL),"copy"=>('6',KeyModifiers::ALT),
        "paste"=>('u',KeyModifiers::CONTROL),"undo"=>('u',KeyModifiers::ALT),"redo"=>('e',KeyModifiers::ALT),
        "mark"=>('a',KeyModifiers::ALT),"comment"=>('3',KeyModifiers::ALT),
        "justify"=>('j',KeyModifiers::ALT),"wordcompletion"=>('w',KeyModifiers::ALT),
        "softwrap"=>('s',KeyModifiers::ALT),"anchor"=>('z',KeyModifiers::ALT),
        _=>return None
    };
    Some(KeyEvent::new(KeyCode::Char(ch),m))
}
struct App {
    buffers:Vec<Buffer>,active:usize,cfg:Config,restricted:bool,
    clipboard:String,status:String,last_search:String,case:bool,regex:bool,
    stop:Arc<AtomicBool>,suspend:Arc<AtomicBool>,recording:bool,macro_keys:Vec<KeyEvent>,
    color_cache:Option<(usize,u64,String,Arc<Vec<Color>>)>,
}
impl App {
    fn b(&self)->&Buffer {&self.buffers[self.active]}
    fn bmut(&mut self)->&mut Buffer {&mut self.buffers[self.active]}
    fn message(&mut self,s:impl Into<String>) {self.status=s.into();}
    fn writable(&mut self)->bool {if self.cfg.view {self.message("View mode: editing disabled");false}else{true}}
    fn next_event(&self)->io::Result<Event>{
        loop {
            if self.stop.load(Ordering::Relaxed){return Err(io::Error::new(io::ErrorKind::Interrupted,"Termination requested"))}
            if self.suspend.swap(false,Ordering::Relaxed){
                self.suspend_terminal()?;
                let (w,h)=terminal::size()?;return Ok(Event::Resize(w,h))
            }
            if event::poll(Duration::from_millis(100))? {return event::read()}
        }
    }
    fn suspend_terminal(&self)->io::Result<()>{
        #[cfg(unix)]{
            execute!(io::stdout(),SetAttribute(Attribute::Reset),Show,DisableMouseCapture,DisableBracketedPaste,LeaveAlternateScreen)?;
            terminal::disable_raw_mode()?;
            signal_hook::low_level::raise(signal_hook::consts::SIGSTOP)?;
            terminal::enable_raw_mode()?;
            execute!(io::stdout(),EnterAlternateScreen,EnableBracketedPaste,Hide)?;
            if self.cfg.mouse{execute!(io::stdout(),EnableMouseCapture)?;}
        }
        Ok(())
    }
    fn tool(&mut self,out:&mut Stdout,kind:&str)->io::Result<()>{
        if self.restricted{self.message("Restricted mode: external tools disabled");return Ok(())}
        if kind=="format" && !self.writable(){return Ok(())}
        let configured=match kind{
            "lint"=>self.syntax().and_then(|s|s.linter.clone()),
            "format"=>self.syntax().and_then(|s|s.formatter.clone()),
            "spell"=>Some(self.cfg.speller.clone().unwrap_or_else(||"aspell list".into())),
            _=>None
        }.unwrap_or_default();
        let Some(command)=self.prompt(out,&format!("{kind} command: "),&configured)?else{return Ok(())};
        if command.trim().is_empty(){return Ok(())}
        let input=self.b().string();
        let result=match external::run(&command,&input,self.b().path.as_deref(),kind=="lint"){
            Ok(r)=>r,Err(e)=>{self.message(format!("Tool failed: {e}"));return Ok(())}
        };
        if kind=="format" && result.success{
            let Some(answer)=self.prompt(out,"Apply formatter output? Y/N ","")?else{return Ok(())};
            if answer.eq_ignore_ascii_case("y"){
                let len=self.b().text.len();self.bmut().replace(0..len,result.stdout.chars().collect());
                self.message("Formatter applied");
            }
        }else{
            let result_text=format!("{}{}",result.stdout,if result.stderr.is_empty(){String::new()}else{format!("\n[stderr]\n{}",result.stderr)});
            if !result_text.is_empty(){
                self.buffers.push(Buffer::from_text(&result_text));self.active=self.buffers.len()-1;
            }
            self.message(if result.success{"Tool completed"}else{"Tool returned nonzero status"});
        }
        Ok(())
    }
    fn syntax(&self)->Option<&syntax::Syntax>{
        let b=self.b();let first:String=b.text[..b.line_end(0)].iter().collect();
        syntax::choose(&self.cfg.syntaxes,b.path.as_deref(),&first,self.cfg.syntax_name.as_deref())
    }
    fn render(&mut self,out:&mut Stdout)->io::Result<()> {
        let (w,h)=terminal::size()?;let w=w as usize;let h=h as usize;
        queue!(out,Hide,SetAttribute(Attribute::Reset),Clear(ClearType::All))?;
        if w<12 || h<5 {safe_line(out,0,"Terminal too small",w,false)?;out.flush()?;return Ok(())}
        let body=h-4;
        let tab=self.cfg.tabsize;let nums=self.cfg.numbers;
        let cat=self.cfg.cat;let soft=self.cfg.softwrap;
        let colors=if let Some(s)=self.syntax(){
            let key=(self.active,self.b().revision(),s.name.clone());
            if let Some((active,rev,name,colors))=&self.color_cache{
                if (*active,*rev,name.as_str())==(key.0,key.1,key.2.as_str()){Some(Arc::clone(colors))}
                else {let colors=Arc::new(s.paint(&self.b().text));self.color_cache=Some((key.0,key.1,key.2,Arc::clone(&colors)));Some(colors)}
            } else {let colors=Arc::new(s.paint(&self.b().text));self.color_cache=Some((key.0,key.1,key.2,Arc::clone(&colors)));Some(colors)}
        }else{None};
        let total=self.buffers.len();let active=self.active+1;
        let b=self.bmut();
        let lines=b.lines();let (row,_)=b.location();
        let gutter=if nums {(lines.len().to_string().len()+2).min(w/2)}else{0};
        let avail=w-gutter;
        let visual=width(&b.text[lines[row].start..b.cursor],tab);
        let rows=display_rows(b,&lines,avail,tab,soft);
        let cursor_row=screen_cursor(&rows,row,b.cursor);
        if cursor_row<b.top {b.top=cursor_row} else if cursor_row>=b.top+body {b.top=cursor_row+1-body}
        if soft {b.left=0} else if visual<b.left {b.left=visual} else if visual>=b.left+avail {b.left=visual+1-avail}
        let name=b.path.as_ref().map(|x|x.to_string_lossy().into_owned()).unwrap_or_else(||"New Buffer".into());
        let title=format!(" Mano 9.3-rust  [{} / {}]  {}{}",active,total,name,if b.dirty(){"  Modified"}else{""});
        safe_line(out,0,&title,w,true)?;
        let selection=b.selection();
        for (screen,item) in rows.iter().skip(b.top).take(body).enumerate() {
            let line=&item.range;let left=if soft {item.start_col}else{b.left};
            let y=(screen+1) as u16;queue!(out,MoveTo(0,y))?;
            if nums {queue!(out,SetAttribute(Attribute::Dim),Print(if line.start==lines[item.line].start {format!("{:>width$}{} ",item.line+1,if b.anchors.contains(&line.start){"+"}else{" "},width=gutter-2)}else{" ".repeat(gutter)}),SetAttribute(Attribute::Reset))?;}
            let mut col=item.start_col;let mut output=0;let mut selected=false;let mut last_color=Color::Reset;
            for index in line.clone() {
                let (s,cw)=cells(b.text[index],col,tab);
                if col+cw<=left && cw>0 {col+=cw;continue}
                if col<left {let n=(col+cw-left).min(avail);queue!(out,Print(" ".repeat(n)))?;output+=n;col+=cw;continue}
                if output+cw>avail {break}
                let is_selected=selection.as_ref().is_some_and(|r|r.contains(&index));
                let color=colors.as_ref().map_or(Color::Reset,|c|c[index]);
                if selected!=is_selected {queue!(out,SetAttribute(if is_selected{Attribute::Reverse}else{Attribute::NoReverse}))?;selected=is_selected;}
                if color!=last_color {queue!(out,SetForegroundColor(color))?;last_color=color;}
                queue!(out,Print(s))?;col+=cw;output+=cw;
            }
            queue!(out,SetAttribute(Attribute::Reset))?;
            if !soft && b.left>0 {queue!(out,MoveTo(gutter as u16,y),SetAttribute(Attribute::Reverse),Print("<"),SetAttribute(Attribute::Reset))?;}
            if !soft && width(&b.text[line.clone()],tab)>b.left+avail {queue!(out,MoveTo((w-1) as u16,y),SetAttribute(Attribute::Reverse),Print(">"),SetAttribute(Attribute::Reset))?;}
        }
        if cat && b.text.is_empty() && body>=12 && avail>=18 {
            let art_h=CAT.len().min(body-2);let art_w=(art_h*40/CAT.len()).min(avail-2);
            let top=2+(body-art_h)/2;let left=gutter+(avail-art_w)/2;
            queue!(out,SetAttribute(Attribute::Dim))?;
            for y in 0..art_h {
                let line=CAT[y*CAT.len()/art_h].as_bytes();
                let art:String=(0..art_w).map(|x|line.get(x*40/art_w).copied().unwrap_or(b' ') as char).collect();
                queue!(out,MoveTo(left as u16,(top+y) as u16),Print(art))?;
            }
            queue!(out,SetAttribute(Attribute::Reset))?;
        }
        let cursor_left=if soft {rows[cursor_row].start_col}else{b.left};
        let (cursor_x,cursor_y)=((gutter+visual.saturating_sub(cursor_left)).min(w-1) as u16,(1+cursor_row-b.top) as u16);
        let status=if self.status.is_empty(){"^G for help"}else{&self.status};
        safe_line(out,(h-3) as u16,status,w,true)?;
        safe_line(out,(h-2) as u16,"^G Help   ^O Write Out   ^F Where Is   ^K Cut   ^S Save",w,false)?;
        safe_line(out,(h-1) as u16,"^X Exit   ^R Read File   M-R Replace   ^U Paste   M-U Undo",w,false)?;
        queue!(out,MoveTo(cursor_x,cursor_y),Show)?;
        out.flush()
    }
    fn prompt(&mut self,out:&mut Stdout,label:&str,initial:&str)->io::Result<Option<String>> {
        let is_file=matches!(label,"Open file: "|"Insert file: "|"File Name to Write: ");
        let mut s:Vec<char>=initial.chars().collect();let mut at=s.len();
        loop {
            self.render(out)?;
            let (w,h)=terminal::size()?;if h<5 || w<12 {match self.next_event()?{Event::Key(k) if k.code==KeyCode::Esc=>return Ok(None),_=>continue}}
            let prefix=clip(label,(w as usize/2).max(1));
            let prefix_w=width(&prefix.chars().collect::<Vec<_>>(),8);
            let space=(w as usize).saturating_sub(prefix_w).max(1);
            let mut start=0;while start<at && width(&s[start..at],8)>=space {start+=1;}
            let visible=clip(&s[start..].iter().collect::<String>(),space);
            safe_line(out,h-3,&format!("{prefix}{visible}"),w as usize,true)?;
            let x=(prefix_w+width(&s[start..at],8)).min(w as usize-1);
            queue!(out,MoveTo(x as u16,h-3),Show)?;out.flush()?;
            match self.next_event()? {
                Event::Paste(t)=>{let v:Vec<_>=t.chars().filter(|c|!c.is_control()).collect();let n=v.len();s.splice(at..at,v);at+=n;}
                Event::Key(k) if k.kind!=KeyEventKind::Release=>match (k.code,k.modifiers) {
                    (KeyCode::Esc,_)|(KeyCode::Char('c'),KeyModifiers::CONTROL)=>return Ok(None),
                    (KeyCode::Enter,_)=>return Ok(Some(s.iter().collect())),
                    (KeyCode::Tab,_) if is_file && !self.restricted=>{
                        let input:String=s.iter().collect();
                        if let Ok(choices)=file_choices(&input) {
                            if choices.len()==1 {
                                let (p,dir)=&choices[0];let mut t=p.to_string_lossy().into_owned();if *dir{t.push('/')}
                                s=t.chars().collect();at=s.len();
                            }else if !choices.is_empty(){
                                if let Some(p)=self.browser(out,&input)?{s=p.chars().collect();at=s.len();}
                            }
                        }
                    }
                    (KeyCode::Char('t'),m) if is_file && !self.restricted && m.contains(KeyModifiers::CONTROL)=>{
                        let input:String=s.iter().collect();
                        if let Some(p)=self.browser(out,&input)?{s=p.chars().collect();at=s.len();}
                    }
                    (KeyCode::Left,_)=>at=at.saturating_sub(1),
                    (KeyCode::Right,_)=>at=(at+1).min(s.len()),
                    (KeyCode::Home,_)=>at=0,(KeyCode::End,_)=>at=s.len(),
                    (KeyCode::Backspace,_)=>if at>0 {at-=1;s.remove(at);},
                    (KeyCode::Delete,_)=>if at<s.len(){s.remove(at);},
                    (KeyCode::Char(c),m) if !m.intersects(KeyModifiers::CONTROL|KeyModifiers::ALT) && !c.is_control()=>{s.insert(at,c);at+=1;},
                    _=>{}
                },
                _=>{}
            }
        }
    }
    fn browser(&mut self,out:&mut Stdout,initial:&str)->io::Result<Option<String>>{
        let p=storage::expand(initial);
        let mut dir=if p.is_dir(){p}else{p.parent().filter(|s|!s.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf()};
        dir=std::fs::canonicalize(&dir).unwrap_or(dir);
        let mut selected=0usize;
        let mut top=0usize;
        loop {
            let mut input=dir.to_string_lossy().into_owned();input.push('/');
            let mut choices=match file_choices(&input){Ok(c)=>c,Err(e)=>{self.message(format!("Browser: {e}"));return Ok(None)}};
            if let Some(parent)=dir.parent(){choices.insert(0,(parent.to_path_buf(),true));}
            let (w,h)=terminal::size()?;let body=h.saturating_sub(2).max(1) as usize;
            selected=selected.min(choices.len().saturating_sub(1));
            if selected<top{top=selected}else if selected>=top+body{top=selected+1-body}
            queue!(out,Hide,Clear(ClearType::All))?;
            safe_line(out,0,&format!(" Browser: {}",dir.display()),w as usize,true)?;
            for (i,(p,is_dir)) in choices.iter().enumerate().skip(top).take(body){
                if i-top+1>=h as usize{break}
                let name=if i==0 && dir.parent().is_some(){"..".into()}else{p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()};
                safe_line(out,(i-top+1) as u16,&format!("{name}{}",if *is_dir{"/"}else{""}),w as usize,i==selected)?;
            }
            if h>1{safe_line(out,h-1,"Arrows: select  Enter: open  Esc: cancel",w as usize,true)?}
            out.flush()?;
            if let Event::Key(k)=self.next_event()?{
                if k.kind==KeyEventKind::Release{continue}
                match k.code{
                    KeyCode::Esc=>return Ok(None),
                    KeyCode::Up=>selected=selected.saturating_sub(1),
                    KeyCode::Down=>selected=(selected+1).min(choices.len().saturating_sub(1)),
                    KeyCode::PageUp=>selected=selected.saturating_sub(body),
                    KeyCode::PageDown=>selected=(selected+body).min(choices.len().saturating_sub(1)),
                    KeyCode::Enter=>if let Some((p,is_dir))=choices.get(selected){
                        if *is_dir{dir=p.clone();selected=0;top=0;}else{return Ok(Some(p.to_string_lossy().into_owned()))}
                    },
                    _=>{}
                }
            }
        }
    }
    fn help(&mut self,out:&mut Stdout)->io::Result<()> {
        let mut top=0usize;
        loop {
            let (w,h)=terminal::size()?;queue!(out,Hide,Clear(ClearType::All))?;
            if h>1 {
                safe_line(out,0," Mano Help",w as usize,true)?;
                for (i,l) in HELP.iter().skip(top).take(h.saturating_sub(2) as usize).enumerate() {safe_line(out,(i+1) as u16,l,w as usize,false)?;}
                safe_line(out,h-1,"^X Close Help",w as usize,true)?;
            }
            out.flush()?;
            if let Event::Key(k)=self.next_event()? {if k.kind==KeyEventKind::Release {continue}
                match k.code {KeyCode::Esc|KeyCode::Char('x')=>return Ok(()),
                    KeyCode::Down|KeyCode::PageDown=>top=(top+1).min(HELP.len()-1),
                    KeyCode::Up|KeyCode::PageUp=>top=top.saturating_sub(1),_=>{}}
            }
        }
    }
    fn write(&mut self,out:&mut Stdout,ask:bool)->io::Result<bool> {
        if !self.writable(){return Ok(false)}
        let old=self.b().path.clone();
        let p=if ask || old.is_none() {
            if self.restricted {
                match old.clone(){Some(p)=>p,None=>{self.message("Restricted mode: no filename");return Ok(false)}}
            } else {
                let initial=old.as_ref().map(|p|p.to_string_lossy().into_owned()).unwrap_or_default();
                let Some(name)=self.prompt(out,"File Name to Write: ",&initial)? else {self.message("Cancelled");return Ok(false)};
                if name.is_empty(){self.message("Filename required");return Ok(false)}
                storage::expand(&name)
            }
        } else {old.clone().unwrap()};
        if self.restricted && old.as_deref()!=Some(p.as_path()) {self.message("Restricted mode: save-as disabled");return Ok(false)}
        let backup=self.cfg.backup;
        let resolved=match storage::resolved(&p){Ok(p)=>p,Err(e)=>{self.message(format!("Write failed: {e}"));return Ok(false)}};
        let new_lock=if self.cfg.locking && !self.restricted && old.as_ref()!=Some(&resolved){
            match storage::lock(&resolved){
                Ok(l)=>Some(l),Err(e)=>{self.message(format!("Lock failed: {e}"));return Ok(false)}
            }
        }else{None};
        match storage::save(self.bmut(),&resolved,backup) {
            Ok(())=>{if let Some(l)=new_lock{self.bmut().lock=Some(l);}self.message(format!("Wrote {}",p.display()));Ok(true)}
            Err(e)=>{self.message(format!("Write failed: {e}"));Ok(false)}
        }
    }
    fn close(&mut self,out:&mut Stdout)->io::Result<bool> {
        if self.b().dirty() {
            let Some(a)=self.prompt(out,"Save modified buffer? (Y/N/Cancel) ","")? else{return Ok(false)};
            match a.to_ascii_lowercase().as_str() {
                "y"|"yes"=>if !self.write(out,false)? {return Ok(false)},
                "n"|"no"=>{},_=>{self.message("Cancelled");return Ok(false)}
            }
        }
        if self.cfg.positionlog {if let Some(p)=self.b().path.as_deref(){if let Err(e)=state::save_position(p,self.b().location()){self.message(format!("Position log: {e}"));}}}
        self.color_cache=None;
        self.buffers.remove(self.active);
        if self.buffers.is_empty(){return Ok(true)}
        self.active=self.active.min(self.buffers.len()-1);self.message("Buffer closed");Ok(false)
    }
    fn read_file(&mut self,out:&mut Stdout,new_buffer:bool)->io::Result<()> {
        if self.restricted {self.message("Restricted mode: opening files disabled");return Ok(())}
        if !new_buffer && !self.writable(){return Ok(())}
        let Some(name)=self.prompt(out,if new_buffer{"Open file: "}else{"Insert file: "},"")? else{return Ok(())};
        if name.is_empty(){return Ok(())}
        let p=storage::expand(&name);
        if new_buffer {
            match storage::open(&p) {Ok(mut b)=>{if self.cfg.locking && !self.cfg.view {if let Some(path)=&b.path {match storage::lock(path){Ok(l)=>b.lock=Some(l),Err(e)=>{self.message(format!("Lock failed: {e}"));return Ok(())}}}} if self.cfg.positionlog {if let Some((r,c))=b.path.as_deref().and_then(state::position){b.goto(r,c);}} self.buffers.push(b);self.active=self.buffers.len()-1;self.message("Opened buffer");},Err(e)=>self.message(format!("Open failed: {e}"))}
        } else {
            match storage::read(&p).and_then(|v|String::from_utf8(v).map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))) {
                Ok(s)=>{self.bmut().insert(&s);self.message("Inserted file");},Err(e)=>self.message(format!("Read failed: {e}"))
            }
        }
        Ok(())
    }
    fn pattern(&self,term:&str)->Result<Regex,regex::Error> {
        let pattern=if self.regex {term.to_owned()}else{regex::escape(term)};
        RegexBuilder::new(&pattern).case_insensitive(!self.case).build()
    }
    fn find(&mut self,out:&mut Stdout,backward:bool,ask:bool)->io::Result<()> {
        if ask {
            let old=self.last_search.clone();
            let Some(s)=self.prompt(out,if backward{"Search backward: "}else{"Search: "},&old)? else{return Ok(())};
            self.last_search=s;
            if self.cfg.historylog {if let Err(e)=state::save_search(&self.last_search){self.message(format!("Search history: {e}"));}}
        }
        if self.last_search.is_empty(){self.message("No search text");return Ok(())}
        let re=match self.pattern(&self.last_search){Ok(r)=>r,Err(e)=>{self.message(format!("Invalid regex: {e}"));return Ok(())}};
        let b=self.b();let s=b.string();let byte=b.text[..b.cursor].iter().map(|c|c.len_utf8()).sum::<usize>();
        let matches:Vec<_>=re.find_iter(&s).map(|m|m.start()).collect();
        let next=if backward {matches.iter().rev().find(|&&p|p<byte).or(matches.last())} else {matches.iter().find(|&&p|p>byte).or(matches.first())};
        if let Some(&p)=next {let n=s[..p].chars().count();self.bmut().move_to(n);self.message("Match found");}
        else {self.message("Not found");}
        Ok(())
    }
    fn replace_all(&mut self,out:&mut Stdout)->io::Result<()> {
        if !self.writable(){return Ok(())}
        let old=self.last_search.clone();
        let Some(from)=self.prompt(out,"Search to replace: ",&old)? else{return Ok(())};
        if from.is_empty(){return Ok(())}
        let Some(to)=self.prompt(out,"Replace with: ","")? else{return Ok(())};
        let re=match self.pattern(&from){Ok(r)=>r,Err(e)=>{self.message(format!("Invalid regex: {e}"));return Ok(())}};
        let s=self.b().string();
        let matches:Vec<_>=re.captures_iter(&s).filter_map(|c|{
            let m=c.get(0)?;let mut replacement=String::new();
            if self.regex {c.expand(&to,&mut replacement)}else{replacement=to.clone()}
            Some((m.start(),m.end(),replacement))
        }).collect();
        if matches.is_empty(){self.message("Not found");return Ok(())}
        let mut accepted=Vec::new();let mut all=false;
        for (a,b,replacement) in matches {
            if !all {
                self.bmut().move_to(s[..a].chars().count());
                let Some(answer)=self.prompt(out,"Replace? Y/N/A(all)/C(cancel): ","")? else{break};
                match answer.to_ascii_lowercase().as_str(){
                    "a"=>all=true,"y"=>{},"n"=>continue,_=>break
                }
            }
            accepted.push((a,b,replacement));
        }
        let count=accepted.len();
        if count>0 {
            // Apply the accepted matches in a single undoable edit, preserving
            // unselected matches and zero-length regex replacements.
            let mut replaced=String::new();let mut offset=0;
            for (a,b,t) in accepted {replaced.push_str(&s[offset..a]);replaced.push_str(&t);offset=b;}
            replaced.push_str(&s[offset..]);let len=self.b().text.len();
            self.bmut().replace(0..len,replaced.chars().collect());
        }
        self.last_search=from;
        if self.cfg.historylog {let _=state::save_search(&self.last_search);}
        self.message(format!("Replaced {count} matches"));Ok(())
    }
    fn goto(&mut self,out:&mut Stdout)->io::Result<()> {
        let Some(s)=self.prompt(out,"Enter line,column: ","")? else{return Ok(())};
        let (a,b)=s.split_once(',').unwrap_or((&s,"1"));
        if let (Ok(row),Ok(col))=(a.trim().parse::<usize>(),b.trim().parse::<usize>()) {
            if row>0 && col>0 {self.bmut().goto(row-1,col-1);return Ok(())}
        }
        self.message("Invalid line or column");Ok(())
    }
    fn cut_copy(&mut self,cut:bool) {
        if cut && !self.writable(){return}
        let range=self.b().line_or_selection();
        self.clipboard=self.b().text[range.clone()].iter().collect();
        if cut {self.bmut().replace(range,vec![]);}else{self.bmut().mark=None;}
        self.message(if cut{"Cut text"}else{"Copied text"});
    }
    fn move_cursor(&mut self,k:KeyEvent) {
        let shift=k.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);
        let b=self.bmut();
        if shift && b.mark.is_none(){b.mark=Some(b.cursor)}
        match k.code {
            KeyCode::Left=>{let n=if ctrl{b.word_left()}else{b.left_grapheme()};b.move_to(n)}
            KeyCode::Right=>{let n=if ctrl{b.word_right()}else{b.right_grapheme()};b.move_to(n)}
            KeyCode::Up=>b.vertical(-1),KeyCode::Down=>b.vertical(1),
            KeyCode::Home=>{let n=if ctrl{0}else{b.line_start(b.cursor)};b.move_to(n)}
            KeyCode::End=>{let n=if ctrl{b.text.len()}else{b.line_end(b.cursor)};b.move_to(n)}
            KeyCode::PageUp|KeyCode::PageDown=>{let n=terminal::size().map_or(20,|(_,h)|h.saturating_sub(5).max(1)) as isize;b.vertical(if k.code==KeyCode::PageUp{-n}else{n})}
            _=>{}
        }
    }
    fn mouse(&mut self,m:MouseEvent){
        if !self.cfg.mouse{return}
        match m.kind{
            MouseEventKind::ScrollUp=>self.bmut().vertical(-3),
            MouseEventKind::ScrollDown=>self.bmut().vertical(3),
            MouseEventKind::Down(MouseButton::Left)=>{
                let Ok((w,h))=terminal::size()else{return};
                if m.row==0 || m.row>=h.saturating_sub(3){return}
                let lines=self.b().lines();
                let gutter=if self.cfg.numbers{(lines.len().to_string().len()+2).min(w as usize/2)}else{0};
                let avail=(w as usize).saturating_sub(gutter).max(1);
                let tab=self.cfg.tabsize;
                let rows=display_rows(self.b(),&lines,avail,tab,self.cfg.softwrap);
                if let Some(r)=rows.get(self.b().top+m.row as usize-1){
                    let left=if self.cfg.softwrap{r.start_col}else{self.b().left};
                    let target=left+(m.column as usize).saturating_sub(gutter);
                    let mut col=r.start_col;let mut index=r.range.start;
                    while index<r.range.end{
                        let cw=cells(self.b().text[index],col,tab).1;
                        if col+cw>target{break}
                        col+=cw;index+=1;
                    }
                    self.bmut().mark=None;self.bmut().move_to(index);
                }
            }
            _=>{}
        }
    }
    fn insert_typed(&mut self,s:&str){
        let hard=self.cfg.hardwrap;let fill=self.cfg.fill;let tab=self.cfg.tabsize;
        self.bmut().insert(s);
        if hard{editing::wrap_line(self.bmut(),fill,tab);}
    }
    fn key(&mut self,out:&mut Stdout,k:KeyEvent)->io::Result<bool>{
        if k.kind==KeyEventKind::Release{return Ok(false)}
        let mapped=self.cfg.bindings.get(&key_name(k)).cloned();
        let k=match mapped {Some(Some(name))=>binding_target(&name).unwrap_or(k),Some(None)=>{self.message("Unbound key");return Ok(false)},None=>k};
        if k.modifiers.contains(KeyModifiers::ALT) && k.code==KeyCode::Char(':'){
            self.recording=!self.recording;
            if self.recording{self.macro_keys.clear();}
            self.message(if self.recording{"Recording macro"}else{"Macro recorded"});return Ok(false)
        }
        if k.modifiers.contains(KeyModifiers::ALT) && k.code==KeyCode::Char(';'){
            if self.recording{self.message("Finish recording first");return Ok(false)}
            if !self.writable(){return Ok(false)}
            for key in self.macro_keys.clone(){self.dispatch(out,key)?;}
            self.message("Macro replayed");return Ok(false)
        }
        if self.recording {
            let direct=!k.modifiers.intersects(KeyModifiers::CONTROL|KeyModifiers::ALT) &&
                matches!(k.code,KeyCode::Char(_)|KeyCode::Left|KeyCode::Right|KeyCode::Up|KeyCode::Down|KeyCode::Home|KeyCode::End|KeyCode::Enter|KeyCode::Tab|KeyCode::Backspace|KeyCode::Delete);
            if direct && self.macro_keys.len()<10000{self.macro_keys.push(k);}
            else {self.message("Macro recording accepts direct edit and movement keys only");return Ok(false)}
        }
        self.dispatch(out,k)
    }
    fn dispatch(&mut self,out:&mut Stdout,k:KeyEvent)->io::Result<bool> {
        if k.kind==KeyEventKind::Release{return Ok(false)}
        self.status.clear();
        let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);
        let alt=k.modifiers.contains(KeyModifiers::ALT);
        if alt {
            if matches!(k.code,KeyCode::Left|KeyCode::Right) {
                let len=self.buffers.len();self.active=(self.active+if k.code==KeyCode::Left{len-1}else{1})%len;return Ok(false)
            }
            if let KeyCode::Char(c)=k.code {match c.to_ascii_lowercase() {
                'u'=>if self.writable(){self.bmut().undo()},
                'e'=>if self.writable(){self.bmut().redo()},
                'a'=>{let b=self.bmut();b.mark=if b.mark.is_some(){None}else{Some(b.cursor)};},
                '6'|'^'=>self.cut_copy(false),
                'g'=>self.goto(out)?,
                'r'=>self.replace_all(out)?,
                'f'=>self.find(out,false,false)?,'b'=>self.find(out,true,false)?,
                'o'=>self.read_file(out,true)?,
                ','=>{let n=self.buffers.len();self.active=(self.active+n-1)%n;},
                '.'=>self.active=(self.active+1)%self.buffers.len(),
                'n'=>self.cfg.numbers=!self.cfg.numbers,
                's'=>{self.cfg.softwrap=!self.cfg.softwrap;self.bmut().top=0;},
                'j'=>if self.writable(){let limit=self.cfg.fill;let tab=self.cfg.tabsize;editing::justify(self.bmut(),limit,tab);},
                '3'=>if self.writable(){let marker=self.syntax().map(|s|s.comment.clone()).unwrap_or_else(||"#".into());editing::toggle_comment(self.bmut(),&marker);},
                'l'=>self.tool(out,"lint")?,
                't'=>self.tool(out,"format")?,
                ' && !editing::complete_word(self.bmut()){self.message("No word completion");},
                'z'=>{self.bmut().toggle_anchor();self.message("Anchor toggled");},
                'p'|'q'=>if let Some(at)=self.b().next_anchor(c=='q'){self.bmut().move_to(at)}else{self.message("No anchors")},
                'c'=>{self.case=!self.case;self.message(if self.case{"Case sensitive"}else{"Case insensitive"});},
                '/'=>{self.regex=!self.regex;self.message(if self.regex{"Regex search"}else{"Literal search"});},
                ']'=>{if let Some(i)=self.b().matching_bracket(){self.bmut().move_to(i)}else{self.message("No matching bracket")}},
                'd'=>{let b=self.b();self.message(format!("{} lines, {} words, {} characters",b.lines().len(),b.string().split_whitespace().count(),b.text.len()));},
                '\\'=>self.bmut().move_to(0),
                _=>self.message("Shortcut not implemented"),
            }return Ok(false)}
        }
        if ctrl {
            if let KeyCode::Char(c)=k.code {match c.to_ascii_lowercase() {
                'x'=>return self.close(out),'g'=>self.help(out)?,
                't'=>self.tool(out,"execute")?,
                'z'=>if self.cfg.suspend{self.suspend_terminal()?;}else{self.message("Suspend disabled");},
                'o'=>{self.write(out,true)?;},'s'=>{self.write(out,false)?;},
                'f'|'w'=>self.find(out,false,true)?,'b'=>self.find(out,true,true)?,
                'r'=>self.read_file(out,false)?,'\\'=>self.replace_all(out)?,
                '_'=>self.goto(out)?,'k'=>self.cut_copy(true),
                'u'=>if self.writable(){let s=self.clipboard.clone();self.bmut().insert(&s);},
                'a'=>{let b=self.bmut();let n=b.line_start(b.cursor);b.move_to(n)},
                'e'=>{let b=self.bmut();let n=b.line_end(b.cursor);b.move_to(n)},
                'p'=>self.bmut().vertical(-1),'n'=>self.bmut().vertical(1),
                'y'|'v'=>{let n=terminal::size().map_or(20,|(_,h)|h.saturating_sub(5).max(1)) as isize;self.bmut().vertical(if c=='y'{-n}else{n})},
                'd'=>if self.writable(){self.bmut().delete()},
                'h'=>if self.writable(){self.bmut().backspace()},
                'c'=>{let (r,c)=self.b().location();self.message(format!("Line {}, column {}",r+1,c+1));},
                'l'=>{},'6'=>{let b=self.bmut();b.mark=if b.mark.is_some(){None}else{Some(b.cursor)};},
                _=>self.message("Shortcut not implemented"),
            }return Ok(false)}
        }
        match k.code {
            KeyCode::Left|KeyCode::Right|KeyCode::Up|KeyCode::Down|KeyCode::Home|KeyCode::End|KeyCode::PageUp|KeyCode::PageDown=>self.move_cursor(k),
            KeyCode::Esc=>self.bmut().mark=None,
            KeyCode::Backspace=>if self.writable(){self.bmut().backspace()},
            KeyCode::Delete=>if self.writable(){self.bmut().delete()},
            KeyCode::Enter=>if self.writable(){
                let indent=if self.cfg.autoindent {let b=self.b();b.text[b.line_start(b.cursor)..b.cursor].iter().take_while(|&&c|c==' '||c=='\t').collect::<String>()}else{String::new()};
                self.bmut().insert(&format!("\n{indent}"));
            },
            KeyCode::Tab=>if self.writable(){if self.cfg.tabs_to_spaces{let b=self.b();let n=width(&b.text[b.line_start(b.cursor)..b.cursor],self.cfg.tabsize);let s=" ".repeat(self.cfg.tabsize-n%self.cfg.tabsize);self.bmut().insert(&s);}else{self.bmut().insert("\t");}},
            KeyCode::Char(c) if !c.is_control()=>if self.writable(){let mut s=[0;4];self.insert_typed(c.encode_utf8(&mut s));},
            _=>{}
        }
        Ok(false)
    }
}
pub fn run(buffers:Vec<Buffer>,cfg:Config,restricted:bool)->io::Result<()> {
    let stop=Arc::new(AtomicBool::new(false));
    let suspend=Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    signal_hook::flag::register(signal_hook::consts::SIGTSTP,Arc::clone(&suspend))?;
    #[cfg(unix)]
    for sig in [signal_hook::consts::SIGTERM,signal_hook::consts::SIGHUP,signal_hook::consts::SIGINT] {
        signal_hook::flag::register(sig,Arc::clone(&stop))?;
    }
    let session=Session::enter(cfg.mouse)?;
    let mut out=io::stdout();
    let last_search=if cfg.historylog{state::search()}else{String::new()};
    let case=cfg.case;let regex=cfg.regex;
    let mut app=App{buffers,active:0,cfg,restricted,clipboard:String::new(),status:String::new(),last_search,case,regex,stop,suspend,recording:false,macro_keys:Vec::new(),color_cache:None};
    let result=(||->io::Result<()>{
        loop {
            app.render(&mut out)?;
            match app.next_event()? {
                Event::Key(k)=>{if app.key(&mut out,k)?{return Ok(())}},
                Event::Paste(s)=>if !app.recording && app.writable(){app.bmut().insert(&s);},
                Event::Mouse(m)=>app.mouse(m),
                _=>{}
            }
        }
    })();
    drop(session);
    if result.is_err() {
        // Never overwrite the original file. Recovery is best effort and is
        // intentionally disabled for restricted sessions.
        if !restricted {
            for b in app.buffers.iter().filter(|b|b.dirty()) {
                match storage::emergency(b){
                    Ok(p)=>eprintln!("Recovery saved: {}",p.display()),
                    Err(e)=>eprintln!("Recovery failed: {e}"),
                }
            }
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn control_characters_are_visible_not_executed() {assert_eq!(clip("\x1b[2J",20),"^[[2J");}
    #[test] fn soft_wrap_rows_and_cursor() {
        let b=Buffer::from_text("abcdef\nxy");
        let rows=display_rows(&b,&b.lines(),3,8,true);
        assert_eq!(rows.iter().map(|r|r.range.clone()).collect::<Vec<_>>(),vec![0..3,3..6,6..6,7..9]);
        assert_eq!(screen_cursor(&rows,0,3),1);
        assert_eq!(screen_cursor(&rows,0,6),2);
    }
    #[test] fn wide_and_tab_cells() {assert_eq!(width(&['猫','\t','x'],8),9);}
}
=>self.tool(out,"spell")?,
                'w'=>if self.writable() && !editing::complete_word(self.bmut()){self.message("No word completion");},
                'z'=>{self.bmut().toggle_anchor();self.message("Anchor toggled");},
                'p'|'q'=>if let Some(at)=self.b().next_anchor(c=='q'){self.bmut().move_to(at)}else{self.message("No anchors")},
                'c'=>{self.case=!self.case;self.message(if self.case{"Case sensitive"}else{"Case insensitive"});},
                '/'=>{self.regex=!self.regex;self.message(if self.regex{"Regex search"}else{"Literal search"});},
                ']'=>{if let Some(i)=self.b().matching_bracket(){self.bmut().move_to(i)}else{self.message("No matching bracket")}},
                'd'=>{let b=self.b();self.message(format!("{} lines, {} words, {} characters",b.lines().len(),b.string().split_whitespace().count(),b.text.len()));},
                '\\'=>self.bmut().move_to(0),
                _=>self.message("Shortcut not implemented"),
            }return Ok(false)}
        }
        if ctrl {
            if let KeyCode::Char(c)=k.code {match c.to_ascii_lowercase() {
                'x'=>return self.close(out),'g'=>self.help(out)?,
                'o'=>{self.write(out,true)?;},'s'=>{self.write(out,false)?;},
                'f'|'w'=>self.find(out,false,true)?,'b'=>self.find(out,true,true)?,
                'r'=>self.read_file(out,false)?,'\\'=>self.replace_all(out)?,
                '_'=>self.goto(out)?,'k'=>self.cut_copy(true),
                'u'=>if self.writable(){let s=self.clipboard.clone();self.bmut().insert(&s);},
                'a'=>{let b=self.bmut();let n=b.line_start(b.cursor);b.move_to(n)},
                'e'=>{let b=self.bmut();let n=b.line_end(b.cursor);b.move_to(n)},
                'p'=>self.bmut().vertical(-1),'n'=>self.bmut().vertical(1),
                'y'|'v'=>{let n=terminal::size().map_or(20,|(_,h)|h.saturating_sub(5).max(1)) as isize;self.bmut().vertical(if c=='y'{-n}else{n})},
                'd'=>if self.writable(){self.bmut().delete()},
                'h'=>if self.writable(){self.bmut().backspace()},
                'c'=>{let (r,c)=self.b().location();self.message(format!("Line {}, column {}",r+1,c+1));},
                'l'=>{},'6'=>{let b=self.bmut();b.mark=if b.mark.is_some(){None}else{Some(b.cursor)};},
                _=>self.message("Shortcut not implemented"),
            }return Ok(false)}
        }
        match k.code {
            KeyCode::Left|KeyCode::Right|KeyCode::Up|KeyCode::Down|KeyCode::Home|KeyCode::End|KeyCode::PageUp|KeyCode::PageDown=>self.move_cursor(k),
            KeyCode::Esc=>self.bmut().mark=None,
            KeyCode::Backspace=>if self.writable(){self.bmut().backspace()},
            KeyCode::Delete=>if self.writable(){self.bmut().delete()},
            KeyCode::Enter=>if self.writable(){
                let indent=if self.cfg.autoindent {let b=self.b();b.text[b.line_start(b.cursor)..b.cursor].iter().take_while(|&&c|c==' '||c=='\t').collect::<String>()}else{String::new()};
                self.bmut().insert(&format!("\n{indent}"));
            },
            KeyCode::Tab=>if self.writable(){if self.cfg.tabs_to_spaces{let b=self.b();let n=width(&b.text[b.line_start(b.cursor)..b.cursor],self.cfg.tabsize);let s=" ".repeat(self.cfg.tabsize-n%self.cfg.tabsize);self.bmut().insert(&s);}else{self.bmut().insert("\t");}},
            KeyCode::Char(c) if !c.is_control()=>if self.writable(){let mut s=[0;4];self.insert_typed(c.encode_utf8(&mut s));},
            _=>{}
        }
        Ok(false)
    }
}
pub fn run(buffers:Vec<Buffer>,cfg:Config,restricted:bool)->io::Result<()> {
    let stop=Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    for sig in [signal_hook::consts::SIGTERM,signal_hook::consts::SIGHUP,signal_hook::consts::SIGINT] {
        signal_hook::flag::register(sig,Arc::clone(&stop))?;
    }
    let session=Session::enter(cfg.mouse)?;
    let mut out=io::stdout();
    let last_search=if cfg.historylog{state::search()}else{String::new()};
    let case=cfg.case;let regex=cfg.regex;
    let mut app=App{buffers,active:0,cfg,restricted,clipboard:String::new(),status:String::new(),last_search,case,regex,stop,recording:false,macro_keys:Vec::new()};
    let result=(||->io::Result<()>{
        loop {
            app.render(&mut out)?;
            match app.next_event()? {
                Event::Key(k)=>{if app.key(&mut out,k)?{return Ok(())}},
                Event::Paste(s)=>if !app.recording && app.writable(){app.bmut().insert(&s);},
                Event::Mouse(m)=>app.mouse(m),
                _=>{}
            }
        }
    })();
    drop(session);
    if result.is_err() {
        // Never overwrite the original file. Recovery is best effort and is
        // intentionally disabled for restricted sessions.
        if !restricted {
            for b in app.buffers.iter().filter(|b|b.dirty()) {
                match storage::emergency(b){
                    Ok(p)=>eprintln!("Recovery saved: {}",p.display()),
                    Err(e)=>eprintln!("Recovery failed: {e}"),
                }
            }
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn control_characters_are_visible_not_executed() {assert_eq!(clip("\x1b[2J",20),"^[[2J");}
    #[test] fn soft_wrap_rows_and_cursor() {
        let b=Buffer::from_text("abcdef\nxy");
        let rows=display_rows(&b,&b.lines(),3,8,true);
        assert_eq!(rows.iter().map(|r|r.range.clone()).collect::<Vec<_>>(),vec![0..3,3..6,6..6,7..9]);
        assert_eq!(screen_cursor(&rows,0,3),1);
        assert_eq!(screen_cursor(&rows,0,6),2);
    }
    #[test] fn wide_and_tab_cells() {assert_eq!(width(&['猫','\t','x'],8),9);}
}
