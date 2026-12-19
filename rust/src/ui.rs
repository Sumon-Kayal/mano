// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{buffer::Buffer,config::Config,editing,external,storage,state,syntax,posix};
use crossterm::{
    cursor::{Hide,MoveTo,Show},
    event::{self,DisableBracketedPaste,EnableBracketedPaste,Event,KeyCode,KeyEvent,KeyEventKind,KeyModifiers,DisableMouseCapture,EnableMouseCapture,MouseEvent,MouseEventKind,MouseButton},
    execute,queue,
    style::{Attribute,Print,SetAttribute,SetForegroundColor,SetBackgroundColor},
    terminal::{self,Clear,ClearType,EnterAlternateScreen,LeaveAlternateScreen},
};
use std::{collections::VecDeque,io::{self,Stdout,Write},ops::Range,path::{Path,PathBuf},rc::Rc,sync::{Arc,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
use unicode_width::{UnicodeWidthChar,UnicodeWidthStr};
use unicode_segmentation::UnicodeSegmentation;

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
    "Ctrl-Up/Down Blocks  M-9/M-0 Paragraphs  M-Up/Down Scroll  ^L Center  M-% Cycle",
    "M-V Verbatim input  M-Y Syntax colors  M-K Cut from cursor  M-M Mouse",
    "M-Shift-H Smart Home  M-Shift-O Tabs to spaces  M-Shift-C Position  M-Shift-Z Zero",
    "M-] Match bracket                  M-N Line numbers",
    "M-C Search case toggle             Alt-/ Regex toggle",
    "Search prompts: M-C case, M-R regex, M-B backward, M-W whole word, Up/Down history, Tab complete",
    "M-S Soft wrap  M-H Hard wrap  M-I Autoindent  M-P Show whitespace",
    "M-j Justify  M-Shift-J Justify all  M-3 Toggle line comment  ^] / M-W Complete",
    "M-} Indent  M-{ Unindent  Shift-Tab Unindent  M-End Cut to end of file  M-Delete Zap",
    "M-Ins / M-\" Toggle anchor  M-PgUp / M-PgDn Previous / next anchor",
    "M-: Record macro  M-; Replay macro (editing, movement, search/replace and go-to-line)",
    "Prompts: ^A/^E Home/End, ^B/^F Left/Right, ^K Clear to end, ^U Paste",
    "File prompts: Tab common-prefix completion and matching names, ^T file browser",
    "Insert prompt: M-F toggle new buffer, M-N toggle conversion; search: ^R switch replace",
    "Browser: Home/End first/last, ^F/^B search names, M-F/M-B repeat, Ctrl-_ go to directory",
    "Horizontal scrolling: Ctrl-Alt-Left/Right (without softwrap or solo)",
    "Write prompt: M-A append, M-P prepend, M-D DOS, M-M Mac, M-B backup, M-O selection",
    "^T Execute tool  M-L Lint  M-T Format  M-$ Spelling correction",
    "M-< / M-> Previous / next linter diagnostic",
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
const MODERN_HELP:&[&str]=&[
    "Modern shortcuts: ^Q Quit  ^S Save  ^O Open  ^W Write Out",
    "^X Cut  ^C Copy  ^V Paste  ^Z Undo  ^Y Redo  ^A Mark",
    "^F Find  ^G Next  ^B Backward  ^D Previous  ^R Replace",
    "^T Go to line  ^P Position  ^E Execute  F1 / ^H Help",
    "Esc or ^Q closes help. Alt shortcuts remain available.",
];
fn preserve_flow_control(enabled:bool)->io::Result<()>{
    if !enabled{return Ok(())}
    #[cfg(any(target_os="linux",target_os="android"))]{
        use std::{mem::MaybeUninit,os::unix::io::AsRawFd};
        let tty=std::fs::File::open("/dev/tty")?;let fd=tty.as_raw_fd();
        let mut state=MaybeUninit::<libc::termios>::uninit();
        // SAFETY: fd is a live controlling terminal and state is writable.
        if unsafe{libc::tcgetattr(fd,state.as_mut_ptr())}<0{return Err(io::Error::last_os_error())}
        let mut state=unsafe{state.assume_init()};
        state.c_iflag|=libc::IXON;
        state.c_iflag&=!libc::IXANY;
        state.c_cc[libc::VSTOP]=19;state.c_cc[libc::VSTART]=17;
        // SAFETY: initialized termios, valid terminal descriptor.
        if unsafe{libc::tcsetattr(fd,libc::TCSANOW,&state)}<0{return Err(io::Error::last_os_error())}
        Ok(())
    }
    #[cfg(not(any(target_os="linux",target_os="android")))]{Err(io::Error::new(io::ErrorKind::Unsupported,"Flow-control preservation is supported on Linux and Android"))}
}
struct Session;
impl Session {
    fn enter(mouse:bool,preserve:bool)->io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard=Self;
        preserve_flow_control(preserve)?;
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
fn glyph(g:&str,col:usize,tab:usize)->(String,usize){
    if g.chars().any(char::is_control){
        let mut out=String::new();let mut w=0;
        for c in g.chars(){let (v,n)=cells(c,col+w,tab);out.push_str(&v);w+=n;}
        (out,w)
    }else{(g.to_owned(),UnicodeWidthStr::width(g))}
}
fn edit_glyph(g:&str,col:usize,tab:usize,show:bool,markers:[char;2])->(String,usize){
    let (mut rendered,cw)=glyph(g,col,tab);
    if show{
        if g=="\t"{rendered=format!("{}{}",markers[0]," ".repeat(cw.saturating_sub(1)));}
        else if g==" "{rendered=markers[1].to_string();}
    }
    (rendered,cw)
}
fn width(text:&[char],tab:usize)->usize {
    let s:String=text.iter().collect();
    s.graphemes(true).fold(0,|n,g|n+glyph(g,n,tab).1)
}
// Map signed, one-based startup coordinates to a grapheme boundary using
// the same display columns as the renderer, including tabs and wide glyphs.
pub(crate) fn goto_position(b:&mut Buffer,line:isize,column:isize,tab:usize){
    let lines=b.lines();
    let (current_row,_)=b.location();
    let row=if line<0{lines.len().saturating_sub(line.unsigned_abs())}
        else if line==0{current_row}else{(line as usize-1).min(lines.len()-1)};
    let range=&lines[row];
    let current_column=width(&b.text[lines[current_row].start..b.cursor],tab);
    let target=if column<0{
        width(&b.text[range.clone()],tab).saturating_sub(column.unsigned_abs()-1)
    }else if column==0{current_column}else{column as usize-1};
    let text:String=b.text[range.clone()].iter().collect();
    let mut index=range.start;let mut visual=0;
    for g in text.graphemes(true){
        let cw=glyph(g,visual,tab).1;
        if visual+cw>target{break}
        index+=g.chars().count();visual+=cw;
    }
    b.move_to(index);
}
fn clip(s:&str,limit:usize)->String {
    let mut out=String::new();let mut n=0;
    for g in s.graphemes(true) {let (v,w)=glyph(g,n,8);if n+w>limit {break}out.push_str(&v);n+=w;}
    out
}
fn safe_line(out:&mut Stdout,y:u16,s:&str,w:usize,reverse:bool)->io::Result<()> {
    painted_line(out,y,s,w,reverse,false,None)
}
fn apply_paint(out:&mut Stdout,paint:syntax::Paint)->io::Result<()>{
    queue!(out,SetAttribute(Attribute::Reset),SetForegroundColor(paint.fg),SetBackgroundColor(paint.bg))?;
    if paint.bold{queue!(out,SetAttribute(Attribute::Bold))?;}
    if paint.italic{queue!(out,SetAttribute(Attribute::Italic))?;}
    Ok(())
}
fn interface_paint(out:&mut Stdout,paint:Option<syntax::Paint>,fallback:Attribute)->io::Result<()>{
    if let Some(paint)=paint{apply_paint(out,paint)}else{queue!(out,SetAttribute(fallback))}
}
fn painted_line(out:&mut Stdout,y:u16,s:&str,w:usize,highlight:bool,bold:bool,paint:Option<syntax::Paint>)->io::Result<()> {
    queue!(out,MoveTo(0,y),Clear(ClearType::CurrentLine))?;
    if let Some(paint)=paint{apply_paint(out,paint)?;}
    else if highlight {queue!(out,SetAttribute(if bold{Attribute::Bold}else{Attribute::Reverse}))?;}
    let t=clip(s,w);let n=width(&t.chars().collect::<Vec<_>>(),8);
    queue!(out,Print(t),Print(" ".repeat(w.saturating_sub(n))),SetAttribute(Attribute::Reset))?;
    Ok(())
}
fn shortcut_line(out:&mut Stdout,y:u16,s:&str,w:usize,key:Option<syntax::Paint>,function:Option<syntax::Paint>)->io::Result<()>{
    if key.is_none()&&function.is_none(){return safe_line(out,y,s,w,false)}
    queue!(out,MoveTo(0,y),Clear(ClearType::CurrentLine))?;
    let mut used=0;
    for token in s.split_inclusive(' '){
        let style=if token.starts_with('^')||token.starts_with("M-")||token.starts_with("F1"){key}else{function};
        apply_paint(out,style.unwrap_or_default())?;
        let text=clip(token,w.saturating_sub(used));used+=width(&text.chars().collect::<Vec<_>>(),8);
        queue!(out,Print(text))?;
        if used>=w{break}
    }
    queue!(out,SetAttribute(Attribute::Reset))?;Ok(())
}
#[derive(Debug)]
struct VisualRow { line: usize, range: Range<usize>, start_col: usize }
fn display_rows(b:&Buffer,lines:&[Range<usize>],avail:usize,tab:usize,soft:bool,atblanks:bool)->Vec<VisualRow>{
    let mut rows=Vec::new();
    for (line,r) in lines.iter().enumerate(){
        let mut start=r.start;let mut start_col=0;let mut col=0;
        if soft {
            let text:String=b.text[r.clone()].iter().collect();
            let mut i=r.start;let mut last_blank=None;
            for g in text.graphemes(true) {
                let cw=glyph(g,col,tab).1;
                if i>start && col-start_col+cw>avail {
                    // Wrap at the most recent completed whitespace grapheme,
                    // but never create a zero-length visual row.
                    let (end,end_col)=last_blank.filter(|&(p,c)|p>start && c>start_col).unwrap_or((i,col));
                    rows.push(VisualRow{line,range:start..end,start_col});
                    start=end;start_col=end_col;last_blank=None;
                    if i>start && col-start_col+cw>avail{
                        rows.push(VisualRow{line,range:start..i,start_col});start=i;start_col=col;
                    }
                }
                col+=cw;i+=g.chars().count();
                if atblanks && g.chars().all(char::is_whitespace){last_blank=Some((i,col));}
            }
        }
        rows.push(VisualRow{line,range:start..r.end,start_col});
        if soft && col-start_col>=avail {
            rows.push(VisualRow{line,range:r.end..r.end,start_col:col});
        }
    }
    rows
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Layout{top:usize,body:usize,status:usize,help:bool}
fn layout(cfg:&Config,h:usize)->Layout{layout_for(cfg,h,false)}
fn layout_for(cfg:&Config,h:usize,status_needed:bool)->Layout{
    let top=if cfg.minibar||cfg.zero{0}else{1+usize::from(cfg.emptyline)};
    let help=!cfg.nohelp&&(!cfg.minibar||cfg.zero);
    let status=h.saturating_sub(if help{3}else{1});
    let body=status.saturating_sub(top)+usize::from(cfg.zero&&!status_needed&&h>0);
    Layout{top,body,status,help}
}
fn line_left(soft:bool,solo:bool,current:bool,visual_left:usize,start_col:usize)->usize{
    if soft{start_col}else if solo&&!current{0}else{visual_left}
}
fn horizontal_offset(visual:usize,left:usize,avail:usize,solo:bool)->usize{
    if solo{
        let step=(avail/2).max(1);
        if visual<left{visual/step*step}else if visual>=left+avail{(visual+1-avail).div_ceil(step)*step}else{left}
    }else if visual<left{visual}else if visual>=left+avail{visual+1-avail}else{left}
}
fn message_delay(cfg:&Config)->Duration{
    Duration::from_millis(if cfg.quickblank&&!cfg.constant_show{800}else{1500})
}
fn message_keys(cfg:&Config)->u8{
    if cfg.zero||cfg.minibar||cfg.quickblank&&!cfg.constant_show{1}else{20}
}
fn modern_key(k:KeyEvent)->KeyEvent{
    if k.code==KeyCode::F(1){return KeyEvent::new(KeyCode::Char('g'),KeyModifiers::CONTROL)}
    if !k.modifiers.contains(KeyModifiers::CONTROL)||k.modifiers.contains(KeyModifiers::ALT){return k}
    let KeyCode::Char(c)=k.code else{return k};
    let (c,m)=match c.to_ascii_lowercase(){
        'q'=>('x',KeyModifiers::CONTROL),'x'=>('k',KeyModifiers::CONTROL),'c'=>('6',KeyModifiers::ALT),
        'v'=>('u',KeyModifiers::CONTROL),'z'=>('u',KeyModifiers::ALT),'y'=>('e',KeyModifiers::ALT),
        'g'=>('f',KeyModifiers::ALT),'o'=>('o',KeyModifiers::ALT),'a'=>('a',KeyModifiers::ALT),
        'd'=>('b',KeyModifiers::ALT),'r'=>('r',KeyModifiers::ALT),'p'=>('c',KeyModifiers::CONTROL),
        't'=>('g',KeyModifiers::ALT),'w'=>('o',KeyModifiers::CONTROL),'e'=>('t',KeyModifiers::CONTROL),
        'h'=>('g',KeyModifiers::CONTROL),
        _=>return k,
    };
    KeyEvent::new(KeyCode::Char(c),m)
}
fn word_char(c:char,wordbounds:bool,wordchars:&str)->bool{
    c.is_alphanumeric() || (wordbounds && !c.is_whitespace() && !c.is_control()) || wordchars.contains(c) || c=='_'
}
fn screen_cursor(rows:&[VisualRow],line:usize,cursor:usize)->usize{
    rows.iter().rposition(|r|r.line==line && r.range.start<=cursor).unwrap_or(0)
}
fn file_choices(input:&str,root:Option<&Path>,relative_to:Option<&Path>)->io::Result<Vec<(PathBuf,bool)>>{
    let (dir,prefix)=input.rsplit_once('/').map_or_else(
        ||(PathBuf::from("."),input),
        |(dir,prefix)|(storage::expand(&format!("{dir}/")),prefix)
    );
    let dir=if !dir.is_absolute(){relative_to.map_or(dir.clone(),|base|base.join(&dir))}else{dir};
    let dir=storage::scoped_path(&dir,root)?;
    let mut choices=Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry=entry?;
        if let Some(name)=entry.file_name().to_str() {
            if name.starts_with(prefix) {
                let path=entry.path();
                // Keep the directory entry's spelling (including a symlink
                // name), but validate its resolved target against the scope.
                if let Ok(target)=storage::scoped_path(&path,root){choices.push((path,target.is_dir()));}
            }
        }
    }
    choices.sort_by(|a,b| b.1.cmp(&a.1)
        .then_with(||browser_name(&a.0,false).to_lowercase().cmp(&browser_name(&b.0,false).to_lowercase()))
        .then_with(||a.0.cmp(&b.0)));
    Ok(choices)
}
// Complete only the final component, leaving a relative or tilde prefix as
// typed. Unicode scalars are never split; listing ambiguous matches does
// not leave the current filename prompt.
fn filename_completion(input:&str,choices:&[(PathBuf,bool)])->Option<(String,Vec<String>)>{
    let names:Vec<_>=choices.iter().map(|(p,_)|browser_name(p,false)).collect();
    let mut common=names.first()?.clone();
    for name in names.iter().skip(1){
        let bytes=common.chars().zip(name.chars()).take_while(|(a,b)|a==b).map(|(c,_)|c.len_utf8()).sum();
        common.truncate(bytes);
    }
    let prefix=input.rfind('/').map_or("",|i|&input[..=i]);
    let mut completed=format!("{prefix}{common}");
    if choices.len()==1&&choices[0].1{completed.push('/');}
    Some((completed,if names.len()>1{names}else{Vec::new()}))
}
fn completion_preview(out:&mut Stdout,names:&[String],layout:Layout,w:usize)->io::Result<()>{
    if names.is_empty()||layout.body==0{return Ok(())}
    let longest=names.iter().map(|s|width(&s.chars().collect::<Vec<_>>(),8)).max().unwrap_or(1).max(1).min(w.max(1));
    let cols=((w+1)/(longest+2)).max(1);
    let rows=names.len().div_ceil(cols).min(layout.body);
    let capacity=rows*cols;
    for row in 0..layout.body{
        let mut line=String::new();
        if row>=layout.body-rows{
            let start=(row-(layout.body-rows))*cols;
            for i in start..(start+cols).min(names.len()).min(capacity){
                let name=if i+1==capacity&&names.len()>capacity{"(more)"}else{names[i].as_str()};
                let clipped=clip(name,longest);let cells=width(&clipped.chars().collect::<Vec<_>>(),8);
                line.push_str(&clipped);
                if i+1<start+cols{line.push_str(&" ".repeat(longest.saturating_sub(cells)+2));}
            }
        }
        safe_line(out,(layout.top+row) as u16,&line,w,false)?;
    }
    Ok(())
}
fn browser_name(path:&Path,parent:bool)->String{
    if parent{"..".into()}else{path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()}
}
// Search only displayed basenames, starting after the selected item and
// wrapping once in either direction. An empty directory never wraps.
fn browser_match(choices:&[(PathBuf,bool)],selected:usize,parent:bool,term:&str,backwards:bool)->Option<usize>{
    let len=choices.len();
    if len==0||term.is_empty(){return None}
    let term=term.to_lowercase();let selected=selected.min(len-1);
    (1..=len).map(|offset|if backwards{(selected+len-offset)%len}else{(selected+offset)%len})
        .find(|&i|browser_name(&choices[i].0,i==0&&parent).to_lowercase().contains(term.as_str()))
}
fn is_word(c:char)->bool{c.is_alphanumeric()||c=='_'}
// History is stored newest-first. Skip an exact match and continue
// cyclically from the last completion, as Nano does.
fn complete_history(history:&[String],prefix:&str,current:&str,index:Option<usize>)->Option<usize>{
    if prefix.is_empty(){return None}
    let start=index.map_or(0,|i|(i+1)%history.len().max(1));
    (0..history.len()).map(|offset|(start+offset)%history.len())
        .find(|&i|history[i].starts_with(prefix)&&history[i]!=current)
}
fn prompt_boundaries(text:&[char])->Vec<usize>{
    let text:String=text.iter().collect();let mut at=0;
    let mut boundaries=vec![0];
    for g in text.graphemes(true){at+=g.chars().count();boundaries.push(at);}
    boundaries
}
fn prompt_move(text:&[char],at:usize,backwards:bool,word:bool,afterends:bool,wordchars:&str)->usize{
    let boundaries=prompt_boundaries(text);
    let mut i=boundaries.partition_point(|p|*p<=at).saturating_sub(1);
    let last=boundaries.len()-1;
    if !word{
        return boundaries[if backwards&&boundaries[i]<at{i}else if backwards{i.saturating_sub(1)}else{(i+1).min(last)}]
    }
    let is_word=|i:usize|i<last&&word_char(text[boundaries[i]],false,wordchars);
    if backwards{
        while i>0&&!is_word(i-1){i-=1;}
        while i>0&&is_word(i-1){i-=1;}
    }else if afterends{
        while i<last&&!is_word(i){i+=1;}
        while i<last&&is_word(i){i+=1;}
    }else{
        while i<last&&is_word(i){i+=1;}
        while i<last&&!is_word(i){i+=1;}
    }
    boundaries[i]
}
fn key_name(k:KeyEvent)->String {
    let prefix=if k.modifiers.contains(KeyModifiers::CONTROL){"^"}else if k.modifiers.contains(KeyModifiers::ALT){"m-"}else{""};
    let name=match k.code {KeyCode::Char(c)=>c.to_ascii_lowercase().to_string(),KeyCode::F(n)=>format!("f{n}"),
        KeyCode::Home=>"home".into(),KeyCode::End=>"end".into(),KeyCode::Up=>"up".into(),KeyCode::Down=>"down".into(),
        KeyCode::Left=>"left".into(),KeyCode::Right=>"right".into(),KeyCode::Insert=>"ins".into(),
        KeyCode::PageUp=>"pgup".into(),KeyCode::PageDown=>"pgdn".into(),
        KeyCode::Tab=>"tab".into(),KeyCode::BackTab=>"shifttab".into(),KeyCode::Enter=>"enter".into(),
        KeyCode::Delete=>"del".into(),KeyCode::Backspace=>"bsp".into(),_=>String::new()};
    if name.is_empty(){String::new()}else{format!("{prefix}{name}")}
}
pub(crate) fn binding_target(name:&str)->Option<KeyEvent>{
    let special=match name{
        "anchor"=>Some((KeyCode::Insert,KeyModifiers::ALT)),
        "prevanchor"=>Some((KeyCode::PageUp,KeyModifiers::ALT)),
        "nextanchor"=>Some((KeyCode::PageDown,KeyModifiers::ALT)),
        "cutrestoffile"=>Some((KeyCode::End,KeyModifiers::ALT)),
        "zap"=>Some((KeyCode::Delete,KeyModifiers::ALT)),
        "left"|"back"=>Some((KeyCode::Left,KeyModifiers::NONE)),
        "right"|"forward"=>Some((KeyCode::Right,KeyModifiers::NONE)),
        "up"|"prevline"=>Some((KeyCode::Up,KeyModifiers::NONE)),
        "down"|"nextline"=>Some((KeyCode::Down,KeyModifiers::NONE)),
        "prevword"=>Some((KeyCode::Left,KeyModifiers::CONTROL)),
        "nextword"=>Some((KeyCode::Right,KeyModifiers::CONTROL)),
        "home"=>Some((KeyCode::Home,KeyModifiers::NONE)),
        "end"=>Some((KeyCode::End,KeyModifiers::NONE)),
        "firstline"=>Some((KeyCode::Home,KeyModifiers::CONTROL)),
        "lastline"=>Some((KeyCode::End,KeyModifiers::CONTROL)),
        "pageup"|"prevpage"=>Some((KeyCode::PageUp,KeyModifiers::NONE)),
        "pagedown"|"nextpage"=>Some((KeyCode::PageDown,KeyModifiers::NONE)),
        "prevbuf"=>Some((KeyCode::Left,KeyModifiers::ALT)),
        "nextbuf"=>Some((KeyCode::Right,KeyModifiers::ALT)),
        "tab"=>Some((KeyCode::Tab,KeyModifiers::NONE)),
        "enter"=>Some((KeyCode::Enter,KeyModifiers::NONE)),
        "backspace"=>Some((KeyCode::Backspace,KeyModifiers::NONE)),
        "delete"=>Some((KeyCode::Delete,KeyModifiers::NONE)),
        "cancel"=>Some((KeyCode::Esc,KeyModifiers::NONE)),
        "scrollleft"=>Some((KeyCode::Left,KeyModifiers::ALT|KeyModifiers::CONTROL)),
        "scrollright"=>Some((KeyCode::Right,KeyModifiers::ALT|KeyModifiers::CONTROL)),
        "chopwordleft"=>Some((KeyCode::Backspace,KeyModifiers::CONTROL)),
        "chopwordright"=>Some((KeyCode::Delete,KeyModifiers::CONTROL)),
        "toprow"=>Some((KeyCode::Home,KeyModifiers::ALT|KeyModifiers::CONTROL)),
        "bottomrow"=>Some((KeyCode::End,KeyModifiers::ALT|KeyModifiers::CONTROL)),
        "scrollup"=>Some((KeyCode::Up,KeyModifiers::ALT)),
        "scrolldown"=>Some((KeyCode::Down,KeyModifiers::ALT)),
        _=>None
    };
    if let Some((code,modifiers))=special{return Some(KeyEvent::new(code,modifiers))}
    let (ch,m)=match name {
        "exit"=>('x',KeyModifiers::CONTROL),"help"=>('g',KeyModifiers::CONTROL),
        "writeout"=>('o',KeyModifiers::CONTROL),"savefile"=>('s',KeyModifiers::CONTROL),
        "whereis"=>('f',KeyModifiers::CONTROL),"wherewas"=>('b',KeyModifiers::CONTROL),
        "replace"=>('r',KeyModifiers::ALT),"gotoline"=>('g',KeyModifiers::ALT),
        "cut"=>('k',KeyModifiers::CONTROL),"copy"=>('6',KeyModifiers::ALT),
        "paste"=>('u',KeyModifiers::CONTROL),"undo"=>('u',KeyModifiers::ALT),"redo"=>('e',KeyModifiers::ALT),
        "mark"=>('a',KeyModifiers::ALT),"comment"=>('3',KeyModifiers::ALT),
        "justify"=>('j',KeyModifiers::ALT),"fulljustify"=>('J',KeyModifiers::ALT),
        "indent"=>('}',KeyModifiers::ALT),"unindent"=>('{',KeyModifiers::ALT),
        "wordcompletion"|"complete"=>('w',KeyModifiers::ALT),
        "insert"=>('r',KeyModifiers::CONTROL),"execute"=>('t',KeyModifiers::CONTROL),
        "findprevious"=>('b',KeyModifiers::ALT),"findnext"=>('f',KeyModifiers::ALT),
        "linter"=>('l',KeyModifiers::ALT),"formatter"=>('t',KeyModifiers::ALT),
        "tospell"|"speller"=>('$',KeyModifiers::ALT),"location"=>('c',KeyModifiers::CONTROL),
        "wordcount"=>('d',KeyModifiers::ALT),"recordmacro"=>(':',KeyModifiers::ALT),
        "runmacro"=>(';',KeyModifiers::ALT),"suspend"=>('z',KeyModifiers::CONTROL),
        "casesens"=>('c',KeyModifiers::ALT),"regexp"=>('/',KeyModifiers::ALT),
        "prevblock"=>('7',KeyModifiers::ALT),"nextblock"=>('8',KeyModifiers::ALT),
        "beginpara"=>('9',KeyModifiers::ALT),"endpara"=>('0',KeyModifiers::ALT),
        "center"=>('l',KeyModifiers::CONTROL),"cycle"=>('%',KeyModifiers::ALT),
        "refresh"=>('l',KeyModifiers::CONTROL|KeyModifiers::SHIFT),
        "discardbuffer"=>('d',KeyModifiers::CONTROL|KeyModifiers::ALT),
        "nosyntax"=>('y',KeyModifiers::ALT),"smarthome"=>('H',KeyModifiers::ALT),
        "cutfromcursor"=>('k',KeyModifiers::ALT),"tabstospaces"=>('O',KeyModifiers::ALT),
        "constantshow"=>('C',KeyModifiers::ALT),"zero"=>('Z',KeyModifiers::ALT),
        "mouse"=>('m',KeyModifiers::ALT),"verbatim"=>('v',KeyModifiers::ALT),
        "softwrap"=>('s',KeyModifiers::ALT),"findbracket"=>(']',KeyModifiers::ALT),
        "whitespacedisplay"=>('p',KeyModifiers::ALT),"autoindent"=>('i',KeyModifiers::ALT),
        "breaklonglines"=>('h',KeyModifiers::ALT),"linenumbers"=>('n',KeyModifiers::ALT),"nohelp"=>('x',KeyModifiers::ALT),
        _=>return None
    };
    Some(KeyEvent::new(KeyCode::Char(ch),m))
}
pub(crate) const OTHER_MENUS:&[&str]=&["search","replace","replacewith","yesno","gotoline","writeout","insert","execute","help","spell","linter","browser","gotodir","whereisfile"];
pub(crate) fn menu_binding_target(name:&str,menu:&str)->Option<KeyEvent>{
    if !OTHER_MENUS.contains(&menu){return None}
    let file=matches!(menu,"insert"|"writeout");
    let search=matches!(menu,"search"|"replace");
    let history=search||matches!(menu,"replacewith"|"execute"|"spell"|"linter"|"whereisfile");
    let browser=menu=="browser";
    let (code,m)=match name{
        "cancel"|"exit"=>(KeyCode::Esc,KeyModifiers::NONE),
        "left"|"back" if menu!="help"=>(KeyCode::Left,KeyModifiers::NONE),
        "right"|"forward" if menu!="help"=>(KeyCode::Right,KeyModifiers::NONE),
        "home"=>(KeyCode::Home,KeyModifiers::NONE),"end"=>(KeyCode::End,KeyModifiers::NONE),
        "prevword" if !browser&&menu!="help"=>(KeyCode::Left,KeyModifiers::CONTROL),
        "nextword" if !browser&&menu!="help"=>(KeyCode::Right,KeyModifiers::CONTROL),
        "cut" if !browser&&menu!="help"=>(KeyCode::Char('k'),KeyModifiers::CONTROL),
        "copy" if !browser&&menu!="help"=>(KeyCode::Char('6'),KeyModifiers::ALT),
        "paste" if !browser&&menu!="help"=>(KeyCode::Char('u'),KeyModifiers::CONTROL),
        "tab" if file||history||menu=="gotodir"=>(KeyCode::Tab,KeyModifiers::NONE),
        "enter" if menu!="help"=>(KeyCode::Enter,KeyModifiers::NONE),
        "delete" if !browser&&menu!="help"=>(KeyCode::Delete,KeyModifiers::NONE),
        "backspace" if !browser&&menu!="help"=>(KeyCode::Backspace,KeyModifiers::NONE),
        "older" if history=>(KeyCode::Up,KeyModifiers::NONE),
        "newer" if history=>(KeyCode::Down,KeyModifiers::NONE),
        "up"|"prevline" if history||browser||menu=="help"=>(KeyCode::Up,KeyModifiers::NONE),
        "down"|"nextline" if history||browser||menu=="help"=>(KeyCode::Down,KeyModifiers::NONE),
        "pageup"|"prevpage" if browser||menu=="help"=>(KeyCode::PageUp,KeyModifiers::NONE),
        "pagedown"|"nextpage" if browser||menu=="help"=>(KeyCode::PageDown,KeyModifiers::NONE),
        "firstline" if menu=="help"=>(KeyCode::Home,KeyModifiers::NONE),
        "lastline" if menu=="help"=>(KeyCode::End,KeyModifiers::NONE),
        "firstfile" if browser=>(KeyCode::Home,KeyModifiers::NONE),
        "lastfile" if browser=>(KeyCode::End,KeyModifiers::NONE),
        "gotodir" if browser=>(KeyCode::Char('_'),KeyModifiers::CONTROL),
        "whereis" if browser=>(KeyCode::Char('f'),KeyModifiers::CONTROL),
        "wherewas" if browser=>(KeyCode::Char('b'),KeyModifiers::CONTROL),
        "findnext" if browser=>(KeyCode::Char('f'),KeyModifiers::ALT),
        "findprevious" if browser=>(KeyCode::Char('b'),KeyModifiers::ALT),
        "casesens" if search=>(KeyCode::Char('c'),KeyModifiers::ALT),
        "regexp" if search=>(KeyCode::Char('r'),KeyModifiers::ALT),
        "backwards" if search=>(KeyCode::Char('b'),KeyModifiers::ALT),
        "flipreplace" if search=>(KeyCode::Char('r'),KeyModifiers::CONTROL),
        "tofiles"|"browser" if file=>(KeyCode::Char('t'),KeyModifiers::CONTROL),
        "append" if menu=="writeout"=>(KeyCode::Char('a'),KeyModifiers::ALT),
        "prepend" if menu=="writeout"=>(KeyCode::Char('p'),KeyModifiers::ALT),
        "dosformat" if menu=="writeout"=>(KeyCode::Char('d'),KeyModifiers::ALT),
        "backup" if menu=="writeout"=>(KeyCode::Char('b'),KeyModifiers::ALT),
        "discardbuffer" if menu=="writeout"=>(KeyCode::Char('d'),KeyModifiers::CONTROL|KeyModifiers::ALT),
        "flipexecute" if matches!(menu,"insert"|"execute")=>(KeyCode::Char('x'),KeyModifiers::CONTROL),
        "flippipe" if menu=="execute"=>(KeyCode::Char('\\'),KeyModifiers::ALT),
        "flipnewbuffer" if matches!(menu,"insert"|"execute")=>(KeyCode::Char('f'),KeyModifiers::ALT),
        "flipconvert" if menu=="insert"=>(KeyCode::Char('n'),KeyModifiers::ALT),
        _=>return None
    };
    Some(KeyEvent::new(code,m))
}
#[derive(Clone)]
enum MacroAction{Key(KeyEvent),Paste(String),Prompt{kind:MacroPrompt,answer:Option<String>,modes:SearchModes}}
#[derive(Clone,Copy,PartialEq,Eq)]
enum MacroPrompt{SearchForward,SearchBackward,SearchReplace,Replacement,ConfirmReplacement,Goto}
impl MacroPrompt{
    fn from_label(label:&str)->Option<Self>{
        Some(match label{
            "Search: "=>Self::SearchForward,"Search backward: "=>Self::SearchBackward,
            "Search to replace: "=>Self::SearchReplace,"Replace with: "=>Self::Replacement,
            "Replace? Y/N/A(all)/C(cancel): "=>Self::ConfirmReplacement,"Enter line,column: "=>Self::Goto,
            _=>return None
        })
    }
}
#[derive(Clone,Copy)]
struct SearchModes{case:bool,regex:bool,backwards:bool,replace:bool,whole_word:bool}
#[derive(Clone,Default)]
struct MacroTape{actions:Vec<MacroAction>,bytes:usize,overflow:bool}
impl MacroTape{
    fn push(&mut self,action:MacroAction){
        let size=match &action{MacroAction::Paste(s)|MacroAction::Prompt{answer:Some(s),..}=>s.len(),_=>0};
        if self.overflow||self.actions.len()>=10000||self.bytes.saturating_add(size)>1024*1024{
            self.overflow=true;return
        }
        self.bytes+=size;self.actions.push(action);
    }
}
struct ReadPrompt{new_buffer:bool,convert:bool,execute:bool,pipe:bool}
struct WritePrompt{mode:storage::WriteMode,format:storage::FileFormat,backup:bool,selection:bool}
struct Completion{buffer:usize,revision:u64,start:usize,end:usize,choices:Vec<String>,index:usize}
#[derive(PartialEq,Eq)]
struct VisualKey{buffer:usize,revision:u64,avail:usize,tab:usize,soft:bool,atblanks:bool}
struct App {
    buffers:Vec<Buffer>,active:usize,cfg:Config,restricted:bool,
    clipboard:String,status:String,status_error:bool,pending_discard:bool,status_since:Instant,status_keys:u8,zero_toggle:bool,syntax_hidden:bool,cycle_aim:usize,last_search:String,case:bool,regex:bool,
    search_history:Vec<String>,replace_history:Vec<String>,command_history:Vec<String>,search_backwards:bool,search_replace:bool,whole_word:bool,spotlight:Option<Range<usize>>,
    diagnostics:Vec<external::Diagnostic>,diagnostic_origin:Option<(usize,u64)>,diagnostic_index:usize,
    stop:Arc<AtomicBool>,suspend:Arc<AtomicBool>,recording:bool,macro_tape:MacroTape,macro_previous:Option<MacroTape>,macro_playback:Option<VecDeque<MacroAction>>,macro_failed:bool,completion:Option<Completion>,
    visual_cache:Option<(VisualKey,Rc<Vec<VisualRow>>)>,
    color_cache:Option<(usize,u64,String,Arc<Vec<syntax::Paint>>)>,
}
impl App {
    fn b(&self)->&Buffer {&self.buffers[self.active]}
    fn bmut(&mut self)->&mut Buffer {&mut self.buffers[self.active]}
    fn message(&mut self,s:impl Into<String>) {self.status=s.into();self.status_error=false;self.status_since=Instant::now();self.status_keys=message_keys(&self.cfg);}
    fn error(&mut self,s:impl Into<String>){self.message(s);self.status_error=true;}
    fn age_message(&mut self){if self.status_keys>0{self.status_keys-=1;}if self.status_keys==0{self.status.clear();}}
    fn status_needed(&self)->bool{!self.status.is_empty()||self.cfg.constant_show}
    fn writable(&mut self)->bool {if self.cfg.view {self.error("View mode: editing disabled");false}else{true}}
    fn next_event(&mut self)->io::Result<Event>{
        loop {
            if self.stop.load(Ordering::Relaxed){return Err(io::Error::new(io::ErrorKind::Interrupted,"Termination requested"))}
            if self.suspend.swap(false,Ordering::Relaxed){
                if self.restricted{self.message("Restricted mode: suspension disabled");}else{self.suspend_terminal()?;}
                let (w,h)=terminal::size()?;return Ok(Event::Resize(w,h))
            }
            if (self.cfg.zero||self.cfg.minibar)&&!self.status.is_empty()&&self.status_since.elapsed()>=message_delay(&self.cfg){
                self.status.clear();self.status_keys=0;let (w,h)=terminal::size()?;return Ok(Event::Resize(w,h))
            }
            if event::poll(Duration::from_millis(100))? {
                let mut ev=event::read()?;
                if self.cfg.rebinddelete{if let Event::Key(k)=&mut ev{k.code=match k.code{KeyCode::Backspace=>KeyCode::Delete,KeyCode::Delete=>KeyCode::Backspace,code=>code};}}
                return Ok(ev)
            }
        }
    }
    fn suspend_terminal(&self)->io::Result<()>{
        #[cfg(unix)]{
            execute!(io::stdout(),SetAttribute(Attribute::Reset),Show,DisableMouseCapture,DisableBracketedPaste,LeaveAlternateScreen)?;
            terminal::disable_raw_mode()?;
            signal_hook::low_level::raise(signal_hook::consts::SIGSTOP)?;
            terminal::enable_raw_mode()?;
            preserve_flow_control(self.cfg.preserve)?;
            execute!(io::stdout(),EnterAlternateScreen,EnableBracketedPaste,Hide)?;
            if self.cfg.mouse{execute!(io::stdout(),EnableMouseCapture)?;}
        }
        Ok(())
    }
    fn diagnostic_move(&mut self,delta:isize){
        let Some((origin,revision))=self.diagnostic_origin else{self.message("No linter diagnostics");return};
        if self.buffers.get(origin).is_none_or(|b|b.revision()!=revision){
            self.diagnostic_origin=None;self.message("Diagnostics expired after editing");return
        }
        if self.diagnostics.is_empty(){self.message("No linter diagnostics");return}
        self.diagnostic_index=self.diagnostic_index.saturating_add_signed(delta).min(self.diagnostics.len()-1);
        let d=self.diagnostics[self.diagnostic_index].clone();
        self.active=origin;self.bmut().goto(d.row,d.col);
        self.message(format!("Diagnostic {}/{}: {}",self.diagnostic_index+1,self.diagnostics.len(),d.message));
    }
    fn spell_correct(&mut self,out:&mut Stdout,words:&str)->io::Result<()>{
        let input=self.b().string();
        let original_cursor=self.b().cursor;
        let mut unique=std::collections::BTreeSet::new();let mut accepted=Vec::new();
        let offsets:Vec<_>=input.char_indices().map(|(i,_)|i).chain(std::iter::once(input.len())).collect();
        fn spell_char(c:char)->bool{is_word(c)||matches!(c,'\''|'-')}
        for word in words.lines().map(str::trim).filter(|s|!s.is_empty()&&s.chars().all(spell_char)).take(500){
            if !unique.insert(word){continue}
            let ranges:Vec<_>=input.match_indices(word).filter_map(|(a,_)|{
                let b=a+word.len();
                if input[..a].chars().next_back().is_some_and(spell_char)||input[b..].chars().next().is_some_and(spell_char){return None}
                Some(offsets.binary_search(&a).ok()?..offsets.binary_search(&b).ok()?)
            }).collect();
            if ranges.is_empty(){continue}
            self.bmut().move_to(ranges[0].start);self.spotlight=Some(ranges[0].clone());
            let Some(replacement)=self.prompt(out,&format!("Spell: {word} -> "),"")?else{break};
            if replacement.is_empty()||replacement==word{continue}
            for r in ranges{accepted.push((r,replacement.chars().collect::<Vec<_>>()));}
        }
        self.spotlight=None;let count=accepted.len();self.bmut().move_to(original_cursor);
        if count>0{self.bmut().replace_many(accepted);}
        self.message(format!("Corrected {count} words"));Ok(())
    }
    fn tool(&mut self,out:&mut Stdout,kind:&str)->io::Result<()>{
        if self.restricted{self.message("Restricted mode: external tools disabled");return Ok(())}
        if self.cfg.operatingdir.is_some(){self.message("Operating directory: external tools disabled");return Ok(())}
        if kind=="execute"{return self.read_or_execute(out,true,true)}
        if matches!(kind,"format"|"spell") && !self.writable(){return Ok(())}
        if matches!(kind,"format"|"spell") && self.b().byte_mode{self.error("Text tools require UTF-8 mode");return Ok(())}
        let configured=match kind{
            "lint"=>self.syntax().and_then(|s|s.linter.clone()),
            "format"=>self.syntax().and_then(|s|s.formatter.clone()),
            "spell"=>Some(self.cfg.speller.clone().unwrap_or_else(||"aspell list".into())),
            _=>None
        }.unwrap_or_default();
        let Some(command)=self.prompt(out,&format!("{kind} command: "),&configured)?else{return Ok(())};
        if command.trim().is_empty(){return Ok(())}
        state::remember(&mut self.command_history,&command);
        if self.cfg.historylog{let _=state::save_commands(&self.command_history);}
        let input=self.b().string();
        let in_place=kind=="format" && !configured.is_empty() && command==configured;
        let result=match external::run(&command,&input,self.b().path.as_deref(),kind=="lint"||in_place){
            Ok(r)=>r,Err(e)=>{self.error(format!("Tool failed: {e}"));return Ok(())}
        };
        if kind=="format" && result.success{
            let formatted=if in_place{
                let Some(snapshot)=result.snapshot else{self.error("Formatter removed or invalidated its temporary file");return Ok(())};snapshot
            }else{result.stdout};
            if formatted==input{self.message("Formatter made no changes");return Ok(())}
            let Some(answer)=self.prompt(out,"Apply formatter output? Y/N ","")?else{return Ok(())};
            if answer.eq_ignore_ascii_case("y"){
                let len=self.b().text.len();self.bmut().replace(0..len,formatted.chars().collect());
                self.message("Formatter applied");
            }
        }else if kind=="spell" && result.success {
            self.spell_correct(out,&result.stdout)?;
        }else{
            let result_text=format!("{}{}",result.stdout,if result.stderr.is_empty(){String::new()}else{format!("\n[stderr]\n{}",result.stderr)});
            if kind=="lint"{
                let diagnostics=external::diagnostics(&result_text,&result.snapshot_path);
                if !diagnostics.is_empty(){
                    self.diagnostics=diagnostics;self.diagnostic_origin=Some((self.active,self.b().revision()));self.diagnostic_index=0;
                    self.diagnostic_move(0);return Ok(())
                }
            }
            if !result_text.is_empty(){
                self.buffers.push(Buffer::from_text(&result_text));self.active=self.buffers.len()-1;
            }
            self.message(if result.success{"Tool completed"}else{"Tool returned nonzero status"});
        }
        Ok(())
    }
    fn syntax(&self)->Option<&syntax::Syntax>{
        let b=self.b();let first:String=b.text[..b.line_end(0)].iter().collect();
        syntax::choose(&self.cfg.syntaxes,b.path.as_deref(),&first,self.cfg.syntax_name.as_deref(),b.magic.as_deref())
    }
    fn visual_rows(&mut self,w:usize)->Rc<Vec<VisualRow>>{
        let lines=self.b().lines();
        let gutter=if self.cfg.numbers{(lines.len().to_string().len()+2).min(w/2)}else{0};
        let key=VisualKey{buffer:self.active,revision:self.b().revision(),avail:w.saturating_sub(gutter+usize::from(self.cfg.indicator)).max(1),tab:self.cfg.tabsize,soft:self.cfg.softwrap,atblanks:self.cfg.atblanks};
        if let Some((old,rows))=&self.visual_cache{if old==&key{return Rc::clone(rows)}}
        let rows=Rc::new(display_rows(self.b(),&lines,key.avail,key.tab,key.soft,key.atblanks));
        self.visual_cache=Some((key,Rc::clone(&rows)));rows
    }
    fn render(&mut self,out:&mut Stdout)->io::Result<()>{self.render_for(out,false)}
    fn render_for(&mut self,out:&mut Stdout,prompting:bool)->io::Result<()> {
        let (w,h)=terminal::size()?;let w=w as usize;let h=h as usize;
        queue!(out,Hide,SetAttribute(Attribute::Reset),Clear(ClearType::All))?;
        if w<12 || h<5 {safe_line(out,0,"Terminal too small",w,false)?;out.flush()?;return Ok(())}
        let show_status=!self.cfg.zero||self.status_needed()||prompting;
        let layout=layout_for(&self.cfg,h,show_status);let body=layout.body;
        let zero=self.cfg.zero;let solo=self.cfg.solosidescroll;let modern=self.cfg.modernbindings;let preserve=self.cfg.preserve;
        if body==0 {safe_line(out,0,"Terminal too small",w,false)?;out.flush()?;return Ok(())}
        let tab=self.cfg.tabsize;let nums=self.cfg.numbers;
        let whitespace=self.cfg.whitespace;let show_whitespace=self.cfg.whitespacedisplay;
        let indicator=self.cfg.indicator;let jumpy=self.cfg.jumpy;
        let guide=self.cfg.guidestripe;let bold=self.cfg.boldtext;let stateflags=self.cfg.stateflags;
        let minibar=self.cfg.minibar;let recording=self.recording;
        let autoindent=self.cfg.autoindent;let hardwrap=self.cfg.hardwrap;
        let cat=self.cfg.cat;let soft=self.cfg.softwrap;let constant=self.cfg.constant_show;
        let colors=if let Some(s)=self.syntax().filter(|_|!self.syntax_hidden){
            let key=(self.active,self.b().revision(),s.name.clone());
            if let Some((active,rev,name,colors))=&self.color_cache{
                if (*active,*rev,name.as_str())==(key.0,key.1,key.2.as_str()){Some(Arc::clone(colors))}
                else {let colors=Arc::new(s.paint(&self.b().text));self.color_cache=Some((key.0,key.1,key.2,Arc::clone(&colors)));Some(colors)}
            } else {let colors=Arc::new(s.paint(&self.b().text));self.color_cache=Some((key.0,key.1,key.2,Arc::clone(&colors)));Some(colors)}
        }else{None};
        let total=self.buffers.len();let active=self.active+1;
        let palette=self.cfg.interface_colors.clone();
        let paint=|name:&str|palette.get(name).copied();
        let stripe=paint("stripecolor").unwrap_or(syntax::Paint{bg:crossterm::style::Color::DarkGrey,..Default::default()});
        let spotlight=self.spotlight.clone();
        let rows=self.visual_rows(w);
        let b=self.bmut();
        let lines=b.lines();let (row,_)=b.location();
        let gutter=if nums {(lines.len().to_string().len()+2).min(w/2)}else{0};
        let avail=w-gutter-usize::from(indicator);
        let visual=width(&b.text[lines[row].start..b.cursor],tab);
        let cursor_row=screen_cursor(&rows,row,b.cursor);
        if cursor_row<b.top {
            b.top=if jumpy{cursor_row.saturating_sub(body/2)}else{cursor_row}
        }else if cursor_row>=b.top+body{
            b.top=if jumpy{cursor_row.saturating_sub(body/2)}else{cursor_row+1-body}
        }
        b.left=if soft{0}else{horizontal_offset(visual,b.left,avail,solo)};
        let name=b.path.as_ref().map(|x|x.to_string_lossy().into_owned()).unwrap_or_else(||"New Buffer".into());
        let title=format!(" Mano 9.3-rust  [{} / {}]  {}{}{}{}",active,total,name,if b.byte_mode{"  [Byte mode]"}else{""},if b.mixed_endings{"  [Mixed LF/CRLF]"}else{""},if b.dirty(){"  Modified"}else{""});
        if !minibar&&!zero {
            painted_line(out,0,&title,w,true,bold,paint("titlecolor"))?;
            if stateflags {
                let flags=format!("{}{}{}{}{}",if autoindent{"I"}else{" "},if b.mark.is_some(){"M"}else{" "},if hardwrap{"L"}else{" "},if recording{"R"}else{" "},if soft{"S"}else{" "});
                queue!(out,MoveTo((w-6) as u16,0))?;
                interface_paint(out,paint("titlecolor"),if bold{Attribute::Bold}else{Attribute::Reverse})?;
                queue!(out,Print(flags),SetAttribute(Attribute::Reset))?;
            }
        }
        let selection=b.selection();
        for (screen,item) in rows.iter().skip(b.top).take(body).enumerate() {
            let line=&item.range;let left=line_left(soft,solo,item.line==row,b.left,item.start_col);
            let y=(screen+layout.top) as u16;queue!(out,MoveTo(0,y))?;
            if nums {interface_paint(out,paint("numbercolor"),Attribute::Dim)?;queue!(out,Print(if line.start==lines[item.line].start {format!("{:>width$}{} ",item.line+1,if b.anchors.contains(&line.start){"+"}else{" "},width=gutter-2)}else{" ".repeat(gutter)}),SetAttribute(Attribute::Reset))?;}
            let mut col=item.start_col;let mut output=0;let mut selected=false;let mut last_color=syntax::Paint::default();
            let text:String=b.text[line.clone()].iter().collect();
            let mut index=line.start;
            for g in text.graphemes(true) {
                let start=index;index+=g.chars().count();
                let (s,cw)=edit_glyph(g,col,tab,show_whitespace,whitespace);
                if col+cw<=left && cw>0 {col+=cw;continue}
                if col<left {let n=(col+cw-left).min(avail);queue!(out,Print(" ".repeat(n)))?;output+=n;col+=cw;continue}
                if output+cw>avail {break}
                let marked=selection.as_ref().is_some_and(|r|r.start<index && start<r.end);
                let illuminated=spotlight.as_ref().is_some_and(|r|r.start<index && start<r.end);
                let mut color=colors.as_ref().map_or(syntax::Paint::default(),|c|c[start]);
                if guide.is_some_and(|g|g-1>=col && g-1<col+cw){
                    if paint("stripecolor").is_some(){color=stripe;}else{color.bg=stripe.bg;}
                }
                let highlight=if illuminated{paint("spotlightcolor")}else if marked{paint("selectedcolor")}else{None};
                if let Some(style)=highlight{color=style;}
                let is_selected=(marked||illuminated)&&highlight.is_none();
                if color!=last_color || selected!=is_selected {
                    queue!(out,SetAttribute(Attribute::Reset),SetForegroundColor(color.fg),SetBackgroundColor(color.bg))?;
                    if color.bold{queue!(out,SetAttribute(Attribute::Bold))?;}
                    if color.italic{queue!(out,SetAttribute(Attribute::Italic))?;}
                    if is_selected{queue!(out,SetAttribute(if bold{Attribute::Bold}else{Attribute::Reverse}))?;}
                    last_color=color;selected=is_selected;
                }
                queue!(out,Print(s))?;col+=cw;output+=cw;
            }
            queue!(out,SetAttribute(Attribute::Reset))?;
            if let Some(g)=guide.and_then(|g|g.checked_sub(1+left)){
                if g>=output && g<avail {queue!(out,MoveTo((gutter+g) as u16,y))?;apply_paint(out,stripe)?;queue!(out,Print(" "),SetAttribute(Attribute::Reset))?;}
            }
            if !soft && left>0 {queue!(out,MoveTo(gutter as u16,y))?;interface_paint(out,paint("arrowcolor"),Attribute::Reverse)?;queue!(out,Print("<"),SetAttribute(Attribute::Reset))?;}
            if !soft && width(&b.text[line.clone()],tab)>left+avail {queue!(out,MoveTo((gutter+avail-1) as u16,y))?;interface_paint(out,paint("arrowcolor"),Attribute::Reverse)?;queue!(out,Print(">"),SetAttribute(Attribute::Reset))?;}
        }
        if let Some(g)=guide.and_then(|g|g.checked_sub(1+if soft||solo{0}else{b.left})).filter(|g|*g<avail){
            for screen in rows.len().saturating_sub(b.top).min(body)..body{
                queue!(out,MoveTo((gutter+g) as u16,(layout.top+screen) as u16))?;apply_paint(out,stripe)?;queue!(out,Print(" "),SetAttribute(Attribute::Reset))?;
            }
        }
        if indicator {
            let total_rows=rows.len().max(body);let thumb=(body*body/total_rows).max(1);
            let start=if total_rows<=body{0}else{b.top.min(total_rows-body)*(body-thumb)/(total_rows-body)};
            for screen in 0..body{
                let is_thumb=screen>=start&&screen<start+thumb;
                queue!(out,MoveTo((w-1) as u16,(layout.top+screen) as u16))?;
                interface_paint(out,if is_thumb{paint("scrollercolor")}else{None},if is_thumb{Attribute::Reverse}else{Attribute::Dim})?;
                queue!(out,Print(if is_thumb{" "}else{"│"}),SetAttribute(Attribute::Reset))?;
            }
        }
        if cat && b.text.is_empty() && body>=12 && avail>=18 {
            let art_h=CAT.len().min(body-2);let art_w=(art_h*40/CAT.len()).min(avail-2);
            let top=layout.top+1+(body-art_h)/2;let left=gutter+(avail-art_w)/2;
            queue!(out,SetAttribute(Attribute::Dim))?;
            for y in 0..art_h {
                let line=CAT[y*CAT.len()/art_h].as_bytes();
                let art:String=(0..art_w).map(|x|line.get(x*40/art_w).copied().unwrap_or(b' ') as char).collect();
                queue!(out,MoveTo(left as u16,(top+y) as u16),Print(art))?;
            }
            queue!(out,SetAttribute(Attribute::Reset))?;
        }
        let cursor_left=if soft {rows[cursor_row].start_col}else{b.left};
        let (cursor_x,cursor_y)=((gutter+visual.saturating_sub(cursor_left)).min(gutter+avail-1) as u16,(layout.top+cursor_row-b.top) as u16);
        let position=format!("Line {}, column {}",row+1,b.cursor-lines[row].start+1);
        let mini=format!("{title} | {position}");
        let status:&str=if self.status.is_empty(){if minibar&&!zero{&mini}else if constant{&position}else if modern{"F1 for help"}else{"^G for help"}}else{&self.status};
        let status_paint=if !self.status.is_empty()&&self.status_error{paint("errorcolor").or(paint("statuscolor"))}
            else if self.status.is_empty()&&minibar&&!zero{paint("minicolor").or(paint("statuscolor"))}else{paint("statuscolor")};
        if show_status{painted_line(out,layout.status as u16,status,w,true,bold,status_paint)?;}
        if layout.help{
            let (a,b)=if modern{("^Q Quit   ^O Open    ^F Find     ^X Cut   ^S Save","^W Write  ^C Copy    ^R Replace  ^V Paste ^Z Undo")}else{(if preserve{"^G Help   ^O Write Out   ^F Where Is   ^K Cut"}else{"^G Help   ^O Write Out   ^F Where Is   ^K Cut   ^S Save"},"^X Exit   ^R Read File   M-R Replace   ^U Paste   M-U Undo")};
            shortcut_line(out,(h-2) as u16,a,w,paint("keycolor"),paint("functioncolor"))?;
            shortcut_line(out,(h-1) as u16,b,w,paint("keycolor"),paint("functioncolor"))?;
        }
        queue!(out,MoveTo(cursor_x,cursor_y),Show)?;
        out.flush()
    }
    fn menu_key(&self,menu:&str,k:KeyEvent)->Option<KeyEvent>{
        let key=key_name(k);
        match self.cfg.menu_bindings.get(&(menu.into(),key.clone())).or_else(||self.cfg.menu_bindings.get(&("all".into(),key))){
            Some(None)=>None,
            Some(Some(name))=>Some(menu_binding_target(name,menu).unwrap_or(k)),
            None=>Some(k)
        }
    }
    fn prompt(&mut self,out:&mut Stdout,label:&str,initial:&str)->io::Result<Option<String>> {
        let kind=MacroPrompt::from_label(label);
        if let Some(queue)=self.macro_playback.as_mut(){
            if let (Some(expected),Some(MacroAction::Prompt{kind,answer,modes}))=(kind,queue.pop_front()){
                if kind==expected{
                    if matches!(kind,MacroPrompt::SearchForward|MacroPrompt::SearchBackward|MacroPrompt::SearchReplace){
                        self.case=modes.case;self.regex=modes.regex;self.search_backwards=modes.backwards;
                        self.search_replace=modes.replace;self.whole_word=modes.whole_word;
                    }
                    return Ok(answer)
                }
            }
            self.macro_failed=true;return Ok(None)
        }
        let answer=self.prompt_options(out,label,initial,None,None,None)?;
        if self.recording{
            if let Some(kind)=kind{
                let modes=SearchModes{case:self.case,regex:self.regex,backwards:self.search_backwards,replace:self.search_replace,whole_word:self.whole_word};
                self.macro_tape.push(MacroAction::Prompt{kind,answer:answer.clone(),modes});
            }else{self.macro_tape.overflow=true;}
        }
        Ok(answer)
    }
    fn prompt_options(&mut self,out:&mut Stdout,label:&str,initial:&str,mut write:Option<&mut WritePrompt>,mut read:Option<&mut ReadPrompt>,directory_base:Option<&Path>)->io::Result<Option<String>> {
        let is_file=matches!(label,"Open file: "|"Insert file: "|"File Name to Write: ");
        let is_directory=label=="Directory: ";
        let is_search=matches!(label,"Search: "|"Search backward: "|"Search to replace: ");
        let is_browser_search=matches!(label,"Search filenames: "|"Search filenames backward: ");
        let is_replace=label=="Replace with: ";let is_command=label.ends_with(" command: ");
        if is_search{self.search_replace=label=="Search to replace: ";}
        let initial_menu=if is_replace{"replacewith"}else if label=="File Name to Write: "{"writeout"}
            else if is_file{"insert"}else if label=="Enter line,column: "{"gotoline"}
            else if label=="Directory: "{"gotodir"}else if is_browser_search{"whereisfile"}else if label=="spell command: "{"spell"}
            else if label=="lint command: "{"linter"}else if is_command{"execute"}else{"yesno"};
        let mut history=if is_search||is_browser_search{self.search_history.clone()}else if is_replace{self.replace_history.clone()}else if is_command{self.command_history.clone()}else{Vec::new()};
        let mut history_index=None;
        let mut history_completion:Option<(String,usize)>=None;
        let mut filename_matches=Vec::new();
        let mut draft=initial.to_owned();
        let mut s:Vec<char>=initial.chars().collect();let mut at=s.len();
        loop {
            let boundaries=prompt_boundaries(&s);
            at=boundaries[boundaries.partition_point(|p|*p<at).min(boundaries.len()-1)];
            self.render_for(out,true)?;
            let (w,h)=terminal::size()?;if h<5 || w<12 {match self.next_event()?{Event::Key(k) if k.code==KeyCode::Esc=>return Ok(None),_=>continue}}
            let modes=if is_search{format!("{}{}{}{}",if self.case{"C"}else{""},if self.regex{"R"}else{""},if self.search_backwards{"B"}else{""},if self.whole_word{"W"}else{""})}else{String::new()};
            let menu=if let Some(opts)=read.as_deref(){if opts.execute{"execute"}else{"insert"}}
                else if is_search{if self.search_replace{"replace"}else{"search"}}else{initial_menu};
            let file_prompt=read.as_deref().map_or(is_file||is_directory,|opts|!opts.execute);
            let label=if let Some(opts)=write.as_deref(){
                let action=match opts.mode{storage::WriteMode::Overwrite=>"File Name to Write: ",storage::WriteMode::Append=>"File Name to Append to: ",storage::WriteMode::Prepend=>"File Name to Prepend to: "};
                let format=match opts.format{storage::FileFormat::Unix=>"",storage::FileFormat::Dos=>"[DOS] ",storage::FileFormat::Mac=>"[Mac] "};
                format!("{action}{format}{}{}",if opts.selection{"[Selection] "}else{""},if opts.backup{"[Backup] "}else{""})
            }else if let Some(opts)=read.as_deref(){
                if opts.execute{format!("execute command: {}{}",if opts.pipe{"[Pipe] "}else{""},if opts.new_buffer{""}else{"[Current buffer] "})}
                else{format!("{}{}",if opts.new_buffer{"Open file: "}else{"Insert file: "},if opts.convert{""}else{"[No conversion] "})}
            }else if is_search{
                let action=if self.search_replace{"Search to replace: "}else if self.search_backwards{"Search backward: "}else{"Search: "};
                if modes.is_empty(){action.to_owned()}else{format!("{action}[{modes}] ")}
            }else{label.to_owned()};
            let prefix=clip(&label,(w as usize/2).max(1));
            let prefix_w=width(&prefix.chars().collect::<Vec<_>>(),8);
            let space=(w as usize).saturating_sub(prefix_w).max(1);
            let mut start=0;for &boundary in &boundaries{start=boundary;if start>=at||width(&s[start..at],8)<space{break;}}
            let visible=clip(&s[start..].iter().collect::<String>(),space);
            let prompt_layout=layout_for(&self.cfg,h as usize,true);
            completion_preview(out,&filename_matches,prompt_layout,w as usize)?;
            let status=prompt_layout.status as u16;
            painted_line(out,status,&format!("{prefix}{visible}"),w as usize,true,self.cfg.boldtext,self.cfg.interface_colors.get("promptcolor").copied())?;
            if write.is_some()&&layout_for(&self.cfg,h as usize,true).help{
                safe_line(out,h-2,"M-A Append  M-P Prepend  M-D DOS  M-M Mac  M-B Backup",w as usize,false)?;
                safe_line(out,h-1,"Enter Write  ^C Cancel  ^T Browse  M-O Selection  Ctrl-Meta-D Discard",w as usize,false)?;
            }else if let Some(opts)=read.as_deref().filter(|_|layout_for(&self.cfg,h as usize,true).help){
                safe_line(out,h-2,if opts.execute{"^X Read file  M-F New/current buffer  M-\\ Pipe input"}else{"^X Execute command  M-F New/current buffer  M-N Conversion"},w as usize,false)?;
                safe_line(out,h-1,"Enter Confirm  ^C Cancel",w as usize,false)?;
            }
            let x=(prefix_w+width(&s[start..at],8)).min(w as usize-1);
            queue!(out,MoveTo(x as u16,status),Show)?;out.flush()?;
            match self.next_event()? {
                Event::Paste(t)=>{history_completion=None;filename_matches.clear();let v:Vec<_>=t.chars().filter(|c|!c.is_control()).collect();let n=v.len();s.splice(at..at,v);at+=n;}
                Event::Key(k) if k.kind!=KeyEventKind::Release=>{
                    let Some(k)=self.menu_key(menu,k)else{continue};
                    if k.code!=KeyCode::Tab{history_completion=None;filename_matches.clear();}
                    let k=if k.modifiers==KeyModifiers::CONTROL{
                        let code=match k.code{
                            KeyCode::Char('a')=>KeyCode::Home,KeyCode::Char('e')=>KeyCode::End,
                            KeyCode::Char('b')=>KeyCode::Left,KeyCode::Char('f')=>KeyCode::Right,
                            KeyCode::Char('d')=>KeyCode::Delete,KeyCode::Char('h')=>KeyCode::Backspace,
                            _=>k.code
                        };
                        if code!=k.code{KeyEvent::new(code,KeyModifiers::NONE)}else{k}
                    }else{k};
                    match (k.code,k.modifiers) {
                    (KeyCode::Esc,_)|(KeyCode::Char('c'),KeyModifiers::CONTROL)=>return Ok(None),
                    (KeyCode::Char('d'),m) if write.is_some()&&m.contains(KeyModifiers::CONTROL|KeyModifiers::ALT)=>{
                        self.pending_discard=true;return Ok(None)
                    },
                    (KeyCode::Char('q'),KeyModifiers::CONTROL) if write.is_some()&&!self.cfg.modernbindings=>{
                        self.pending_discard=true;return Ok(None)
                    },
                    (KeyCode::Char('q'),KeyModifiers::CONTROL) if self.cfg.modernbindings=>return Ok(None),
                    (KeyCode::Enter,_)=>return Ok(Some(s.iter().collect())),
                    (KeyCode::Char('r'),m) if is_search&&m.contains(KeyModifiers::CONTROL)=>self.search_replace=!self.search_replace,
                    (KeyCode::Char('x'),m) if read.is_some()&&m.contains(KeyModifiers::CONTROL)=>{
                        let opts=read.as_deref_mut().unwrap();
                        if !opts.execute&&self.cfg.operatingdir.is_some(){
                            self.error("Operating directory: external tools disabled");
                        }else{
                            opts.execute=!opts.execute;opts.pipe=false;
                            history=if opts.execute{self.command_history.clone()}else{Vec::new()};
                            history_index=None;draft=s.iter().collect();
                        }
                    },
                    (KeyCode::Char(c),m) if read.is_some()&&m.contains(KeyModifiers::ALT)&&matches!(c.to_ascii_lowercase(),'f'|'n'|'\\')=>{
                        let opts=read.as_deref_mut().unwrap();
                        match c.to_ascii_lowercase(){'f'=>opts.new_buffer=!opts.new_buffer,'n' if !opts.execute=>opts.convert=!opts.convert,'\\' if opts.execute=>opts.pipe=!opts.pipe,_=>{}}
                    },
                    (KeyCode::Char(c),m) if write.is_some() && m.contains(KeyModifiers::ALT)&&matches!(c.to_ascii_lowercase(),'a'|'p'|'d'|'m'|'b'|'o')=>{
                        let opts=write.as_deref_mut().unwrap();
                        use storage::{WriteMode,FileFormat};
                        match c.to_ascii_lowercase(){
                            'a'=>opts.mode=if opts.mode==WriteMode::Append{WriteMode::Overwrite}else{WriteMode::Append},
                            'p'=>opts.mode=if opts.mode==WriteMode::Prepend{WriteMode::Overwrite}else{WriteMode::Prepend},
                            'd'=>opts.format=if opts.format==FileFormat::Dos{FileFormat::Unix}else{FileFormat::Dos},
                            'm'=>opts.format=if opts.format==FileFormat::Mac{FileFormat::Unix}else{FileFormat::Mac},
                            'b'=>opts.backup=!opts.backup,
                            'o' if self.b().selection().is_some()=>opts.selection=!opts.selection,
                            _=>{}
                        }
                    },
                    (KeyCode::Char(c),m) if is_search && m.contains(KeyModifiers::ALT) && matches!(c.to_ascii_lowercase(),'c'|'r'|'b'|'w')=>{
                        match c.to_ascii_lowercase(){'c'=>self.case=!self.case,'r'=>self.regex=!self.regex,'b'=>self.search_backwards=!self.search_backwards,'w'=>self.whole_word=!self.whole_word,_=>{}}
                    }
                    (KeyCode::Up,_) if !history.is_empty()=>{
                        if history_index.is_none(){draft=s.iter().collect();}
                        let i=history_index.map_or_else(||usize::from(history.first().is_some_and(|v|v==&draft) && history.len()>1),|i:usize|i+1).min(history.len()-1);
                        history_index=Some(i);s=history[i].chars().collect();at=s.len();
                    }
                    (KeyCode::Down,_) if history_index.is_some()=>{
                        if let Some(i)=history_index.and_then(|i|i.checked_sub(1)){history_index=Some(i);s=history[i].chars().collect();}
                        else{history_index=None;s=draft.chars().collect();}
                        at=s.len();
                    }
                    (KeyCode::Tab,_) if !file_prompt&&!history.is_empty()=>{
                        let current:String=s.iter().collect();
                        let (prefix,last)=history_completion.as_ref().map_or_else(||(current.clone(),history_index),|(prefix,index)|(prefix.clone(),Some(*index)));
                        if let Some(i)=complete_history(&history,&prefix,&current,last){
                            if history_index.is_none(){draft=current;}
                            s=history[i].chars().collect();at=s.len();history_index=Some(i);
                            history_completion=Some((prefix,i));
                        }
                    }
                    (KeyCode::Tab,_) if file_prompt && !self.restricted=>{
                        if at==s.len(){
                            filename_matches.clear();
                            let input:String=s.iter().collect();
                            if let Ok(mut choices)=file_choices(&input,self.cfg.operatingdir.as_deref(),directory_base) {
                                if is_directory{choices.retain(|(_,is_dir)|*is_dir);}
                                if let Some((completed,names))=filename_completion(&input,&choices){
                                    s=completed.chars().collect();at=s.len();filename_matches=names;
                                }
                            }
                        }
                    }
                    (KeyCode::Char('t'),m) if file_prompt && !is_directory && !self.restricted && m.contains(KeyModifiers::CONTROL)=>{
                        let input:String=s.iter().collect();
                        if let Some(p)=self.browser(out,&input)?{
                            if read.is_some(){return Ok(Some(p))}
                            s=p.chars().collect();at=s.len();
                        }
                    }
                    (KeyCode::Left,m)|(KeyCode::Right,m)=>{
                        at=prompt_move(&s,at,k.code==KeyCode::Left,m.contains(KeyModifiers::CONTROL),self.cfg.afterends,&self.cfg.wordchars);
                    },
                    (KeyCode::Home,_)=>at=0,(KeyCode::End,_)=>at=s.len(),
                    (KeyCode::Backspace,_)=>if at>0 {
                        let previous=prompt_move(&s,at,true,false,false,"");s.drain(previous..at);at=previous;
                    },
                    (KeyCode::Delete,_)=>if at<s.len(){
                        let next=prompt_move(&s,at,false,false,false,"");s.drain(at..next);
                    },
                    (KeyCode::Char('k'),KeyModifiers::CONTROL)|(KeyCode::F(9),_)=>{
                        if at==s.len(){at=0;}s.truncate(at);
                    },
                    (KeyCode::Char('6'|'^'),KeyModifiers::ALT)=>{
                        if !s.is_empty(){self.clipboard=s.iter().collect();at=0;}
                    },
                    (KeyCode::Char('u'),KeyModifiers::CONTROL)|(KeyCode::F(10),_)=>{
                        let v:Vec<_>=self.clipboard.split('\n').next().unwrap_or("").chars().filter(|c|!c.is_control()).collect();
                        let n=v.len();s.splice(at..at,v);at+=n;
                    },
                    (KeyCode::Char(c),m) if !m.intersects(KeyModifiers::CONTROL|KeyModifiers::ALT) && !c.is_control()=>{s.insert(at,c);at+=1;},
                    _=>{}
                    }
                },
                _=>{}
            }
        }
    }
    fn browser(&mut self,out:&mut Stdout,initial:&str)->io::Result<Option<String>>{
        let p=storage::expand(initial);
        let mut dir=if p.is_dir(){p}else{p.parent().filter(|s|!s.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf()};
        dir=match storage::scoped_path(&dir,self.cfg.operatingdir.as_deref()){Ok(p)=>p,Err(e)=>{self.error(format!("Browser: {e}"));return Ok(None)}};
        let mut selected=0usize;
        let mut top=0usize;
        let mut browser_status=String::new();
        loop {
            let mut input=dir.to_string_lossy().into_owned();input.push('/');
            let mut choices=match file_choices(&input,self.cfg.operatingdir.as_deref(),None){Ok(c)=>c,Err(e)=>{self.error(format!("Browser: {e}"));return Ok(None)}};
            let parent=dir.parent().filter(|p|self.cfg.operatingdir.as_ref().is_none_or(|r|p.starts_with(r)));
            if let Some(parent)=parent{choices.insert(0,(parent.to_path_buf(),true));}
            let (w,h)=terminal::size()?;let body=h.saturating_sub(2).max(1) as usize;
            selected=selected.min(choices.len().saturating_sub(1));
            if selected<top{top=selected}else if selected>=top+body{top=selected+1-body}
            queue!(out,Hide,Clear(ClearType::All))?;
            safe_line(out,0,&format!(" Browser: {}",dir.display()),w as usize,true)?;
            for (i,(p,is_dir)) in choices.iter().enumerate().skip(top).take(body){
                if i-top+1>=h as usize{break}
                let name=browser_name(p,i==0&&parent.is_some());
                safe_line(out,(i-top+1) as u16,&format!("{name}{}",if *is_dir{"/"}else{""}),w as usize,i==selected)?;
            }
            if h>1{safe_line(out,h-1,if browser_status.is_empty(){"Arrows: select  Enter: open  ^F: Search  Esc: cancel"}else{&browser_status},w as usize,true)?}
            if self.cfg.showcursor && h>1 {queue!(out,MoveTo(0,(selected-top+1).min(h as usize-1) as u16),Show)?;}
            out.flush()?;
            if let Event::Key(k)=self.next_event()?{
                if k.kind==KeyEventKind::Release{continue}
                let Some(k)=self.menu_key("browser",k)else{continue};
                let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);let alt=k.modifiers.contains(KeyModifiers::ALT);
                browser_status.clear();
                let search=match k.code{
                    KeyCode::Char('f') if ctrl&&!alt=>Some((true,false)),
                    KeyCode::Char('b') if ctrl&&!alt=>Some((true,true)),
                    KeyCode::Char('w') if ctrl&&!alt&&!self.cfg.modernbindings&&!self.cfg.preserve=>Some((true,false)),
                    KeyCode::Char('q') if ctrl&&!alt&&!self.cfg.modernbindings&&!self.cfg.preserve=>Some((true,true)),
                    KeyCode::F(6)=>Some((true,false)),
                    KeyCode::Char('f'|'w') if alt&&!ctrl=>Some((false,false)),
                    KeyCode::Char('b'|'q') if alt&&!ctrl=>Some((false,true)),
                    KeyCode::Char('g') if ctrl&&!alt&&self.cfg.modernbindings=>Some((false,false)),
                    KeyCode::Char('d') if ctrl&&!alt&&self.cfg.modernbindings=>Some((false,true)),
                    _=>None,
                };
                if let Some((ask,backwards))=search{
                    if ask{
                        let label=if backwards{"Search filenames backward: "}else{"Search filenames: "};
                        let Some(term)=self.prompt(out,label,"")?else{continue};
                        if !term.is_empty(){self.remember_search(&term);}
                    }
                    if self.last_search.is_empty(){browser_status="No current search pattern".into();}
                    else if let Some(next)=browser_match(&choices,selected,parent.is_some(),&self.last_search,backwards){
                        browser_status=(if next==selected{"This is the only occurrence"}else if (backwards&&next>selected)||(!backwards&&next<selected){"Search Wrapped"}else{"Match found"}).into();
                        selected=next;
                    }else{browser_status="Not found".into();}
                    continue
                }
                let code=match k.code{
                    KeyCode::Char('c'|'t'|'x') if ctrl=>KeyCode::Esc,
                    KeyCode::Char('q') if ctrl&&self.cfg.modernbindings=>KeyCode::Esc,
                    KeyCode::F(2)=>KeyCode::Esc,
                    KeyCode::Char('p') if ctrl=>KeyCode::Up,KeyCode::Char('n') if ctrl=>KeyCode::Down,
                    KeyCode::Char('y') if ctrl=>KeyCode::PageUp,KeyCode::Char('v') if ctrl=>KeyCode::PageDown,
                    KeyCode::Backspace|KeyCode::F(7)=>KeyCode::PageUp,
                    KeyCode::Char(' ')|KeyCode::F(8)=>KeyCode::PageDown,
                    KeyCode::Char('\\') if alt=>KeyCode::Home,KeyCode::Char('/') if alt=>KeyCode::End,
                    KeyCode::Char('g') if alt=>KeyCode::Char('_'),
                    _=>k.code
                };
                match code{
                    KeyCode::Esc=>return Ok(None),
                    KeyCode::Home=>selected=0,
                    KeyCode::End=>selected=choices.len().saturating_sub(1),
                    KeyCode::Char('_') if ctrl||alt=>{
                        if let Some(name)=self.prompt_options(out,"Directory: ","",None,None,Some(&dir))?{
                            let candidate=storage::expand(&name);
                            let candidate=if candidate.is_absolute(){candidate}else{dir.join(candidate)};
                            match storage::scoped_path(&candidate,self.cfg.operatingdir.as_deref()){
                                Ok(next) if next.is_dir()=>{dir=next;selected=0;top=0;},
                                _=>self.error("Browser: invalid directory"),
                            }
                        }
                    },
                    KeyCode::Up|KeyCode::Left=>selected=selected.saturating_sub(1),
                    KeyCode::Down|KeyCode::Right=>selected=(selected+1).min(choices.len().saturating_sub(1)),
                    KeyCode::PageUp=>selected=selected.saturating_sub(body),
                    KeyCode::PageDown=>selected=(selected+body).min(choices.len().saturating_sub(1)),
                    KeyCode::Enter=>if let Some((p,is_dir))=choices.get(selected){
                        if *is_dir{
                            // Resolve again when entering a symlink, so parent
                            // navigation stays within the validated directory.
                            match storage::scoped_path(p,self.cfg.operatingdir.as_deref()){
                                Ok(next) if next.is_dir()=>{dir=next;selected=0;top=0;},
                                _=>browser_status="Browser: invalid directory".into(),
                            }
                        }else{return Ok(Some(p.to_string_lossy().into_owned()))}
                    },
                    _=>{}
                }
            }
        }
    }
    fn help(&mut self,out:&mut Stdout)->io::Result<()> {
        let mut top=0usize;
        let help=if self.cfg.modernbindings{MODERN_HELP.iter().chain(HELP.iter()).copied().collect::<Vec<_>>()}else{HELP.to_vec()};
        loop {
            let (w,h)=terminal::size()?;queue!(out,Hide,Clear(ClearType::All))?;
            if h>1 {
                safe_line(out,0," Mano Help",w as usize,true)?;
                for (i,l) in help.iter().skip(top).take(h.saturating_sub(2) as usize).enumerate() {safe_line(out,(i+1) as u16,l,w as usize,false)?;}
                safe_line(out,h-1,if self.cfg.modernbindings{"^Q Close Help"}else{"^X Close Help"},w as usize,true)?;
            }
            if self.cfg.showcursor && h>1 {queue!(out,MoveTo(0,1),Show)?;}
            out.flush()?;
            if let Event::Key(k)=self.next_event()? {if k.kind==KeyEventKind::Release {continue}
                let Some(k)=self.menu_key("help",k)else{continue};
                match k.code {KeyCode::Esc|KeyCode::Char('x')=>return Ok(()),
                    KeyCode::Char('q') if self.cfg.modernbindings=>return Ok(()),
                    KeyCode::Down=>top=(top+1).min(help.len()-1),KeyCode::PageDown=>top=(top+h.saturating_sub(2).max(1) as usize).min(help.len()-1),
                    KeyCode::Up=>top=top.saturating_sub(1),KeyCode::PageUp=>top=top.saturating_sub(h.saturating_sub(2).max(1) as usize),KeyCode::Home=>top=0,KeyCode::End=>top=help.len().saturating_sub(h.saturating_sub(2).max(1) as usize),_=>{}}
            }
        }
    }
    fn write(&mut self,out:&mut Stdout,ask:bool)->io::Result<bool> {
        if !self.writable(){return Ok(false)}
        let old=self.b().path.clone();
        let mut options=WritePrompt{mode:storage::WriteMode::Overwrite,format:storage::FileFormat::of(self.b()),backup:self.cfg.backup,selection:ask&&!self.restricted&&self.b().selection().is_some()};
        let p=if ask || old.is_none() {
            if self.restricted {
                match old.clone(){Some(p)=>p,None=>{self.message("Restricted mode: no filename");return Ok(false)}}
            } else {
                let initial=if options.selection{String::new()}else{old.as_ref().map(|p|p.to_string_lossy().into_owned()).unwrap_or_default()};
                let Some(name)=self.prompt_options(out,"File Name to Write: ",&initial,if ask{Some(&mut options)}else{None},None,None)? else {self.message("Cancelled");return Ok(false)};
                if name.is_empty(){self.error("Filename required");return Ok(false)}
                storage::expand(&name)
            }
        } else {old.clone().unwrap()};
        if self.restricted && old.as_deref()!=Some(p.as_path()) {self.message("Restricted mode: save-as disabled");return Ok(false)}
        let backup=options.backup;
        let resolved=match storage::scoped_path(&p,self.cfg.operatingdir.as_deref()){Ok(p)=>p,Err(e)=>{self.error(format!("Write failed: {e}"));return Ok(false)}};
        if options.selection||options.mode!=storage::WriteMode::Overwrite{
            if self.buffers.iter().any(|b|b.path.as_ref()==Some(&resolved)){self.error("Cannot export into an open buffer's file");return Ok(false)}
            let mut allow_existing=false;
            if resolved.exists()&&options.mode!=storage::WriteMode::Overwrite{
                let Some(answer)=self.prompt(out,"Append/prepend to existing file? Y/N ","")?else{return Ok(false)};
                if !answer.eq_ignore_ascii_case("y"){self.message("Write cancelled");return Ok(false)}
                allow_existing=true;
            }
            let _lock=if self.cfg.locking{match storage::lock(&resolved){Ok(l)=>Some(l),Err(e)=>{self.error(format!("Lock failed: {e}"));return Ok(false)}}}else{None};
            let range=if options.selection{self.b().selection().unwrap_or(0..self.b().text.len())}else{0..self.b().text.len()};
            return match storage::export(self.b(),&resolved,range,options.mode,options.format,backup,self.cfg.backupdir.as_deref(),self.cfg.operatingdir.as_deref(),!self.cfg.nonewlines&&!options.selection,allow_existing){
                Ok(())=>{self.message(format!("Exported {}",p.display()));Ok(true)},
                Err(e)=>{self.error(format!("Write failed: {e}"));Ok(false)}
            }
        }
        if old.as_ref()==Some(&resolved) && self.b().unread.is_some() && !self.b().is_fifo(){
            let Some(answer)=self.prompt(out,"Replace unread file? Y/N ","")?else{return Ok(false)};
            if !answer.eq_ignore_ascii_case("y"){self.message("Write cancelled");return Ok(false)}
        }
        let new_lock=if self.cfg.locking && !self.restricted && old.as_ref()!=Some(&resolved){
            match storage::lock(&resolved){
                Ok(l)=>Some(l),Err(e)=>{self.error(format!("Lock failed: {e}"));return Ok(false)}
            }
        }else{None};
        let backupdir=self.cfg.backupdir.clone();let root=self.cfg.operatingdir.clone();let ensure_newline=!self.cfg.nonewlines;
        match storage::save_with_format(self.bmut(),&resolved,backup,backupdir.as_deref(),root.as_deref(),ensure_newline,options.format) {
            Ok(())=>{if let Some(l)=new_lock{self.bmut().lock=Some(l);}self.message(format!("Wrote {}",p.display()));Ok(true)}
            Err(e)=>{self.error(format!("Write failed: {e}"));Ok(false)}
        }
    }
    fn close(&mut self,out:&mut Stdout)->io::Result<bool> {
        if self.b().dirty() && self.cfg.save_on_exit {
            if !self.write(out,false)?{return Ok(false)}
        }else if self.b().dirty() {
            let Some(a)=self.prompt(out,"Save modified buffer? (Y/N/Cancel) ","")? else{return Ok(false)};
            match a.to_ascii_lowercase().as_str() {
                "y"|"yes"=>if !self.write(out,false)? {return Ok(false)},
                "n"|"no"=>{},_=>{self.message("Cancelled");return Ok(false)}
            }
        }
        self.close_current()
    }
    fn discard(&mut self,out:&mut Stdout)->io::Result<bool>{
        if self.b().dirty(){
            let Some(answer)=self.prompt(out,"Discard unsaved changes? Y/N ","")?else{return Ok(false)};
            if !answer.eq_ignore_ascii_case("y"){self.message("Discard cancelled");return Ok(false)}
        }
        self.close_current()
    }
    fn close_current(&mut self)->io::Result<bool>{
        if self.cfg.positionlog {if let Some(p)=self.b().path.as_deref(){if let Err(e)=state::save_position(p,self.b().location()){self.error(format!("Position log: {e}"));}}}
        self.color_cache=None;self.visual_cache=None;self.diagnostic_origin=None;
        self.buffers.remove(self.active);
        if self.buffers.is_empty(){return Ok(true)}
        self.active=self.active.min(self.buffers.len()-1);self.message("Buffer closed");Ok(false)
    }
    fn read_file(&mut self,out:&mut Stdout,new_buffer:bool)->io::Result<()> {
        if self.restricted {self.message("Restricted mode: opening files disabled");return Ok(())}
        self.read_or_execute(out,new_buffer,false)
    }
    fn read_or_execute(&mut self,out:&mut Stdout,new_buffer:bool,execute:bool)->io::Result<()> {
        if !new_buffer && !self.writable(){return Ok(())}
        let mut options=ReadPrompt{new_buffer,convert:!self.cfg.no_convert,execute,pipe:false};
        let label=if execute{"execute command: "}else if new_buffer{"Open file: "}else{"Insert file: "};
        let Some(name)=self.prompt_options(out,label,"",None,Some(&mut options),None)? else{return Ok(())};
        if name.is_empty(){return Ok(())}
        if options.execute{return self.execute_input(out,&name,&options)}
        let new_buffer=options.new_buffer;
        if !new_buffer&&!self.writable(){return Ok(())}
        let p=match storage::scoped_path(&storage::expand(&name),self.cfg.operatingdir.as_deref()){Ok(p)=>p,Err(e)=>{self.error(format!("Open failed: {e}"));return Ok(())}};
        if new_buffer {
            match storage::open_with_conversion(&p,options.convert) {Ok(mut b)=>{if self.cfg.unix_output{b.cr=false;b.crlf=false;}if self.cfg.magic{crate::detect_magic(&mut b);}if self.cfg.locking && !self.cfg.view {if let Some(path)=&b.path {match storage::lock(path){Ok(l)=>b.lock=Some(l),Err(e)=>{self.error(format!("Lock failed: {e}"));return Ok(())}}}} if self.cfg.positionlog {if let Some((r,c))=b.path.as_deref().and_then(state::position){b.goto(r,c);}} self.buffers.push(b);self.active=self.buffers.len()-1;self.message("Opened buffer");},Err(e)=>self.error(format!("Open failed: {e}"))}
        } else {
            match storage::read(&p).and_then(|v|String::from_utf8(v).map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))) {
                Ok(s)=>{let (text,_,_)=storage::normalize_text(&s,options.convert,false);if self.insert_text(&text){self.message("Inserted file");}},Err(e)=>self.error(format!("Read failed: {e}"))
            }
        }
        Ok(())
    }
    fn execute_input(&mut self,out:&mut Stdout,command:&str,options:&ReadPrompt)->io::Result<()>{
        if self.restricted||self.cfg.operatingdir.is_some(){self.error("External tools disabled in this session");return Ok(())}
        if !options.new_buffer&&!self.writable(){return Ok(())}
        if options.pipe&&self.b().byte_mode{self.error("Pipe input requires UTF-8 mode");return Ok(())}
        let range=self.b().selection().unwrap_or(0..self.b().text.len());
        let input=if options.pipe{self.b().text[range.clone()].iter().collect::<String>()}else{String::new()};
        state::remember(&mut self.command_history,command);
        if self.cfg.historylog{let _=state::save_commands(&self.command_history);}
        let result=match external::run(command,&input,None,false){Ok(r)=>r,Err(e)=>{self.error(format!("Tool failed: {e}"));return Ok(())}};
        if options.new_buffer||!result.success{
            let text=format!("{}{}",result.stdout,if result.stderr.is_empty(){String::new()}else{format!("\n[stderr]\n{}",result.stderr)});
            if !text.is_empty(){self.buffers.push(Buffer::from_text(&text));self.active=self.buffers.len()-1;}
            if result.success{self.message("Tool completed");}else{self.error("Tool returned nonzero status");}
            return Ok(())
        }
        if options.pipe{
            let Some(answer)=self.prompt(out,"Apply command output? Y/N ","")?else{return Ok(())};
            if !answer.eq_ignore_ascii_case("y"){self.message("Command output discarded");return Ok(())}
            self.bmut().replace(range,result.stdout.chars().collect());
        }else if !self.insert_text(&result.stdout){return Ok(())}
        if result.stderr.is_empty(){self.message("Tool completed");}else{self.message("Tool completed with stderr");}
        Ok(())
    }
    fn remember_search(&mut self,value:&str){
        self.last_search=value.to_owned();state::remember(&mut self.search_history,value);
        if self.cfg.historylog{if let Err(e)=state::save_history(false,&self.search_history){self.error(format!("Search history: {e}"));}}
    }
    fn matches(&self,term:&str,text:&str)->Result<Vec<posix::Match>,String>{
        let mut matches=posix::search_matches(term,text,self.case,self.regex)?;
        if self.whole_word{matches.retain(|m|{
            let r=m.range();!r.is_empty() && !text[..r.start].chars().next_back().is_some_and(|c|word_char(c,self.cfg.wordbounds,&self.cfg.wordchars)) && !text[r.end..].chars().next().is_some_and(|c|word_char(c,self.cfg.wordbounds,&self.cfg.wordchars))
        });}
        Ok(matches)
    }
    fn find(&mut self,out:&mut Stdout,backward:bool,ask:bool)->io::Result<()> {
        self.search_backwards=backward;
        if ask {
            let old=self.last_search.clone();
            let Some(s)=self.prompt(out,if backward{"Search backward: "}else{"Search: "},&old)? else{return Ok(())};
            if s.is_empty(){return Ok(())}
            if self.search_replace{return self.replace_from(out,s)}
            self.remember_search(&s);
        }
        if self.last_search.is_empty(){self.message("No search text");return Ok(())}
        let b=self.b();let s=b.string();let byte=b.text[..b.cursor].iter().map(|c|c.len_utf8()).sum::<usize>();
        let matches=match self.matches(&self.last_search,&s){Ok(m)=>m,Err(e)=>{self.error(format!("Invalid regex: {e}"));return Ok(())}};
        let next=if self.search_backwards{matches.iter().rev().find(|m|m.range().start<byte).or(matches.last())}
            else{matches.iter().find(|m|m.range().start>byte).or(matches.first())};
        if let Some(m)=next{
            let r=m.range();let a=s[..r.start].chars().count();let z=a+s[r].chars().count();
            self.bmut().move_to(a);self.spotlight=Some(a..z);self.message("Match found");
        }else{self.spotlight=None;self.error("Not found");}
        Ok(())
    }
    fn replace_all(&mut self,out:&mut Stdout)->io::Result<()> {
        if !self.writable(){return Ok(())}
        let old=self.last_search.clone();
        let Some(from)=self.prompt(out,"Search to replace: ",&old)? else{return Ok(())};
        if from.is_empty(){return Ok(())}
        if !self.search_replace{
            self.remember_search(&from);return self.find(out,self.search_backwards,false)
        }
        self.replace_from(out,from)
    }
    fn replace_from(&mut self,out:&mut Stdout,from:String)->io::Result<()>{
        if !self.writable(){return Ok(())}
        let last_replace=self.replace_history.first().cloned().unwrap_or_default();
        let Some(to)=self.prompt(out,"Replace with: ",&last_replace)? else{return Ok(())};
        if self.b().byte_mode && to.chars().any(|c|c as u32>255){self.message("Replacement outside byte mode");return Ok(())}
        let s=self.b().string();
        let raw=match self.matches(&from,&s){Ok(m)=>m,Err(e)=>{self.error(format!("Invalid regex: {e}"));return Ok(())}};
        self.remember_search(&from);state::remember(&mut self.replace_history,&to);
        if self.cfg.historylog{let _=state::save_history(true,&self.replace_history);}
        let original_cursor=self.b().cursor;let mark=self.b().mark;let selected=self.b().selection();
        let mut offsets:Vec<usize>=s.char_indices().map(|(i,_)|i).collect();offsets.push(s.len());
        let mut matches:Vec<_>=raw.into_iter().filter_map(|m|{
            let r=m.range();let a=offsets.binary_search(&r.start).ok()?;let z=offsets.binary_search(&r.end).ok()?;
            if selected.as_ref().is_some_and(|sel|a<sel.start || z>sel.end){return None}
            let replacement=if self.regex{m.expand(&s,&to)}else{to.clone()};
            Some((a..z,replacement.chars().collect::<Vec<_>>()))
        }).collect();
        if matches.is_empty(){self.error("Not found");return Ok(())}
        if self.search_backwards{matches.reverse();}
        self.bmut().mark=None;
        let mut accepted=Vec::new();let mut all=false;
        for (range,replacement) in matches {
            if !all {
                self.bmut().move_to(range.start);self.spotlight=Some(range.clone());
                let Some(answer)=self.prompt(out,"Replace? Y/N/A(all)/C(cancel): ","")? else{break};
                match answer.to_ascii_lowercase().as_str(){
                    "a"=>all=true,"y"=>{},"n"=>continue,_=>break
                }
            }
            accepted.push((range,replacement));
        }
        self.spotlight=None;
        self.bmut().move_to(original_cursor);
        if self.macro_playback.as_ref().is_some_and(|queue|matches!(queue.front(),Some(MacroAction::Prompt{kind:MacroPrompt::ConfirmReplacement,..}))){
            self.macro_failed=true;
        }
        if self.macro_playback.is_some()&&self.macro_failed{self.bmut().mark=mark;return Ok(())}
        let count=accepted.len();
        if count>0 {self.bmut().replace_many(accepted);}else{self.bmut().mark=mark;}
        self.message(format!("Replaced {count} matches"));Ok(())
    }
    fn goto(&mut self,out:&mut Stdout)->io::Result<()> {
        let Some(s)=self.prompt(out,"Enter line,column: ","")? else{return Ok(())};
        let s=s.trim();let relative=s.starts_with("++")||s.starts_with("--");
        if let Some((mut row,col))=crate::parse_coordinates(if relative{&s[1..]}else{s}){
            if relative{row=((self.b().location().0+1) as isize).saturating_add(row).max(1);}
            let tab=self.cfg.tabsize;goto_position(self.bmut(),row,col,tab);return Ok(())
        }
        self.error("Invalid line or column");Ok(())
    }
    fn indent(&mut self,remove:bool){
        if !self.writable(){return}
        let custom=self.syntax().and_then(|s|s.tabgives.clone());
        let tab=self.cfg.tabsize;
        let indent=custom.clone().unwrap_or_else(||if self.cfg.tabs_to_spaces{" ".repeat(tab)}else{"\t".into()});
        editing::indent_lines(self.bmut(),&indent,custom.is_some(),tab,remove);
    }
    fn justify(&mut self,full:bool){
        if !self.writable(){return}
        let limit=self.cfg.fill_width(terminal::size().map_or(80,|(w,_)|w as usize));
        let tab=self.cfg.tabsize;let trim=self.cfg.trimblanks;let book=self.cfg.bookstyle&&!self.cfg.autoindent;
        let quote=self.cfg.quotestr.clone();
        let punct=self.cfg.punct.clone();let brackets=self.cfg.brackets.clone();
        if full{editing::full_justify(self.bmut(),limit,tab,trim,book,quote.as_ref(),&punct,&brackets);}
        else{editing::justify(self.bmut(),limit,tab,trim,book,quote.as_ref(),&punct,&brackets);}
    }
    fn paragraph_move(&mut self,backwards:bool){
        let pos=editing::paragraph_position(self.b(),backwards,self.cfg.bookstyle&&!self.cfg.autoindent,self.cfg.quotestr.as_ref());
        self.bmut().move_to(pos);
    }
    fn block_move(&mut self,backwards:bool){
        let pos=editing::block_position(self.b(),backwards);self.bmut().move_to(pos);
    }
    fn horizontal_scroll(&mut self,backwards:bool){
        if self.cfg.softwrap||self.cfg.solosidescroll{self.error("Horizontal scrolling unavailable with soft wrap or solo scroll");return}
        let Ok((w,h))=terminal::size()else{return};
        let tab=self.cfg.tabsize;let lines=self.b().lines();let b=self.b();
        let gutter=if self.cfg.numbers{(lines.len().to_string().len()+2).min(w as usize/2)}else{0};
        let avail=(w as usize).saturating_sub(gutter+usize::from(self.cfg.indicator)).max(1);
        let left=if backwards{b.left.saturating_sub(tab.max(2))}else{b.left.saturating_add(tab.max(2))};
        let row=b.location().0;
        let body=layout(&self.cfg,h as usize).body.max(1);
        let target=if !backwards&&width(&b.text[lines[row].clone()],tab)<left{
            (b.top..(b.top+body).min(lines.len())).min_by_key(|&i|if width(&b.text[lines[i].clone()],tab)>=left{i.abs_diff(row)}else{usize::MAX}).filter(|&i|width(&b.text[lines[i].clone()],tab)>=left)
        }else{Some(row)};
        let Some(row)=target else{return};
        let col=width(&b.text[b.line_start(b.cursor)..b.cursor],tab).clamp(left,left+avail-1);
        let b=self.bmut();goto_position(b,row as isize+1,col as isize+1,tab);b.left=left;
    }
    fn viewport(&mut self,action:&str){
        let Ok((w,h))=terminal::size()else{return};
        let body=layout(&self.cfg,h as usize).body.max(1);
        let rows=self.visual_rows(w as usize);let b=self.b();let current=screen_cursor(&rows,b.location().0,b.cursor);
        let top=b.top;
        match action{
            "center"|"cycle"=>{
                let offset=if action=="center"{body/2}else{match self.cycle_aim{0=>body/2,1=>0,_=>body-1}};
                if action=="cycle"{self.cycle_aim=(self.cycle_aim+1)%3;}
                self.bmut().top=current.saturating_sub(offset);
            },
            "top"|"bottom"=>{
                let row=if action=="top"{top}else{top.saturating_add(body-1)}.min(rows.len()-1);
                self.bmut().move_to(rows[row].range.start);
            },
            "up"|"down"=>{
                let target=if action=="up"{top.saturating_sub(1)}else{(top+1).min(rows.len()-1)};
                let last=(target+body-1).min(rows.len()-1);
                if current<target||current>last{self.bmut().move_to(rows[current.clamp(target,last)].range.start);}
                self.bmut().top=target;
            },
            _=>{}
        }
    }
    fn verbatim(&mut self,out:&mut Stdout)->io::Result<()>{
        if !self.writable(){return Ok(())}
        self.message("Verbatim Input");self.render(out)?;
        loop{
            let event=self.next_event()?;
            let literal=match event{
                Event::Key(k) if k.kind!=KeyEventKind::Release=>{
                    match k.code{
                        KeyCode::Char(c) if c.is_ascii_hexdigit()&&!k.modifiers.intersects(KeyModifiers::CONTROL|KeyModifiers::ALT)=>{
                            self.verbatim_unicode(out,c)?
                        },
                        KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::CONTROL)=>{
                            let c=c.to_ascii_uppercase();
                            if c=='?' {Some("\x7f".to_owned())}
                            else if c==' '||('@'..='_').contains(&c){char::from_u32((c as u32)&31).map(|c|c.to_string())}
                            else{None}
                        },
                        KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT)=>Some(format!("\x1b{c}")),
                        KeyCode::Char(c)=>Some(c.to_string()),
                        KeyCode::Enter=>Some("\n".into()),KeyCode::Tab=>Some("\t".into()),
                        KeyCode::Esc=>Some("\x1b".into()),KeyCode::Backspace=>Some("\x7f".into()),
                        _=>None
                    }
                },
                Event::Paste(text)=>Some(text),
                Event::Resize(_,_)=>{self.render(out)?;continue},
                _=>continue
            };
            if let Some(text)=literal{if self.insert_text(&text){self.message("Verbatim inserted");}}
            else{self.error("Invalid verbatim input");}
            return Ok(())
        }
    }
    fn verbatim_unicode(&mut self,out:&mut Stdout,first:char)->io::Result<Option<String>>{
        let mut value=first.to_digit(16).unwrap_or(0);let mut digits=1;
        while digits<6{
            self.message(format!("Unicode Input: {value:0digits$X}"));self.render(out)?;
            match self.next_event()?{
                Event::Key(k) if k.kind!=KeyEventKind::Release=>{
                    match k.code{
                        KeyCode::Enter|KeyCode::Char(' ')=>break,
                        KeyCode::Char(c) if c.is_ascii_hexdigit()&&!k.modifiers.intersects(KeyModifiers::CONTROL|KeyModifiers::ALT)=>{
                            value=(value<<4)|c.to_digit(16).unwrap_or(0);digits+=1;
                        },
                        _=>return Ok(None)
                    }
                },
                Event::Resize(_,_)=>return Ok(None),
                _=>continue
            }
        }
        Ok(char::from_u32(value).map(|c|c.to_string()))
    }
    fn cut_rest(&mut self){
        if !self.writable(){return}
        let b=self.b();let range=b.cursor..b.text.len();
        if range.is_empty(){return}
        self.clipboard=self.b().text[range.clone()].iter().collect();
        self.bmut().replace(range,vec![]);self.message("Cut to end of file");
    }
    fn cut_copy(&mut self,cut:bool) {
        if cut && !self.writable(){return}
        let b=self.b();
        let range=if cut && self.cfg.cut_from_cursor && b.selection().is_none(){
            let end=b.line_end(b.cursor);b.cursor..if end==b.cursor{(end+1).min(b.text.len())}else{end}
        }else{b.line_or_selection()};
        self.clipboard=self.b().text[range.clone()].iter().collect();
        if cut {self.bmut().replace(range,vec![]);}else{self.bmut().mark=None;}
        self.message(if cut{"Cut text"}else{"Copied text"});
    }
    fn vertical(&mut self,delta:isize){
        if !self.cfg.softwrap{self.bmut().vertical(delta);return}
        let Ok((w,_))=terminal::size()else{self.bmut().vertical(delta);return};
        let rows=self.visual_rows(w as usize);let b=self.b();let lines=b.lines();let tab=self.cfg.tabsize;
        let (line,_)=b.location();let current=screen_cursor(&rows,line,b.cursor);
        let col=width(&b.text[lines[line].start..b.cursor],tab).saturating_sub(rows[current].start_col);
        let desired=b.preferred.unwrap_or(col);
        let row=current.saturating_add_signed(delta).min(rows.len()-1);
        let target=&rows[row];let text:String=b.text[target.range.clone()].iter().collect();
        let mut index=target.range.start;let mut column=target.start_col;
        let target_col=column+desired;
        let mut last=index;
        for g in text.graphemes(true){
            let cw=glyph(g,column,tab).1;
            if column+cw>target_col{break}
            last=index;index+=g.chars().count();column+=cw;
        }
        if index==target.range.end && rows.get(row+1).is_some_and(|r|r.line==target.line && r.range.start==index) {index=last;}
        let b=self.bmut();b.move_to(index);b.preferred=Some(desired);
    }
    fn move_cursor(&mut self,k:KeyEvent) {
        let shift=k.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);
        if shift && self.b().mark.is_none(){let cursor=self.b().cursor;self.bmut().mark=Some(cursor);}
        match k.code{
            KeyCode::Up=>{if ctrl{self.block_move(true)}else{self.vertical(-1)}return},
            KeyCode::Down=>{if ctrl{self.block_move(false)}else{self.vertical(1)}return},
            KeyCode::PageUp|KeyCode::PageDown=>{let n=terminal::size().map_or(20,|(_,h)|layout(&self.cfg,h as usize).body.saturating_sub(1).max(1)) as isize;self.vertical(if k.code==KeyCode::PageUp{-n}else{n});return},
            _=>{}
        }
        let smart_home=self.cfg.smart_home;let afterends=self.cfg.afterends;let bounds=self.cfg.wordbounds;let chars=self.cfg.wordchars.clone();
        let b=self.bmut();
        match k.code {
            KeyCode::Left=>{let n=if ctrl{b.word_left(|c|word_char(c,bounds,&chars))}else{b.left_grapheme()};b.move_to(n)}
            KeyCode::Right=>{let n=if ctrl{b.word_right(|c|word_char(c,bounds,&chars),afterends)}else{b.right_grapheme()};b.move_to(n)}
            KeyCode::Home=>{let n=if ctrl{0}else{
                let start=b.line_start(b.cursor);
                if smart_home{
                    let indent=start+b.text[start..b.line_end(b.cursor)].iter().take_while(|&&c|c==' '||c=='\t').count();
                    if b.cursor==indent{start}else{indent}
                }else{start}
            };b.move_to(n)}
            KeyCode::End=>{let n=if ctrl{b.text.len()}else{b.line_end(b.cursor)};b.move_to(n)}
            _=>{}
        }
    }
    fn mouse(&mut self,m:MouseEvent){
        if !self.cfg.mouse{return}
        match m.kind{
            MouseEventKind::ScrollUp=>self.vertical(-3),
            MouseEventKind::ScrollDown=>self.vertical(3),
            MouseEventKind::Down(MouseButton::Left)=>{
                let Ok((w,h))=terminal::size()else{return};
                let layout=layout_for(&self.cfg,h as usize,self.status_needed());
                if (m.row as usize)<layout.top || m.row as usize>=layout.top+layout.body || (self.cfg.indicator && m.column==w.saturating_sub(1)){return}
                let lines=self.b().lines();
                let gutter=if self.cfg.numbers{(lines.len().to_string().len()+2).min(w as usize/2)}else{0};
                let tab=self.cfg.tabsize;
                let rows=self.visual_rows(w as usize);
                if let Some(r)=rows.get(self.b().top+m.row as usize-layout.top){
                    let left=line_left(self.cfg.softwrap,self.cfg.solosidescroll,r.line==self.b().location().0,self.b().left,r.start_col);
                    let target=left+(m.column as usize).saturating_sub(gutter);
                    let mut col=r.start_col;let mut index=r.range.start;
                    let text:String=self.b().text[r.range.clone()].iter().collect();
                    for g in text.graphemes(true){
                        let cw=glyph(g,col,tab).1;
                        if col+cw>target{break}
                        col+=cw;index+=g.chars().count();
                    }
                    self.bmut().mark=None;self.bmut().move_to(index);
                }
            }
            _=>{}
        }
    }
    fn insert_text(&mut self,s:&str)->bool{
        if self.b().byte_mode && s.chars().any(|c|c as u32>255){
            self.message("Byte mode: only U+0000..U+00FF can be inserted");return false
        }
        self.bmut().insert(s);true
    }
    fn insert_typed(&mut self,s:&str){
        let hard=self.cfg.hardwrap;
        let fill=if hard{self.cfg.fill_width(terminal::size().map_or(80,|(w,_)|w as usize))}else{0};
        let tab=self.cfg.tabsize;let trim=self.cfg.trimblanks;let quote=self.cfg.quotestr.clone();
        if !self.insert_text(s){return}
        if hard{editing::wrap_line(self.bmut(),fill,tab,trim,quote.as_ref());}
    }
    fn complete(&mut self){
        if !self.writable(){return}
        let mut completion=if let Some(c)=self.completion.take().filter(|c|c.buffer==self.active && c.revision==self.b().revision() && c.end==self.b().cursor){
            Completion{index:(c.index+1)%c.choices.len(),..c}
        }else{
            let Some((range,choices))=editing::complete_candidates(self.b())else{self.message("No word completion");return};
            Completion{buffer:self.active,revision:self.b().revision(),start:range.start,end:range.end,choices,index:0}
        };
        let choice=completion.choices[completion.index].clone();
        self.bmut().replace(completion.start..completion.end,choice.chars().collect());
        completion.end=self.b().cursor;completion.revision=self.b().revision();
        self.message(format!("Completion {}/{}",completion.index+1,completion.choices.len()));
        self.completion=Some(completion);
    }
    fn paste_event(&mut self,s:String){
        self.age_message();self.completion=None;self.spotlight=None;
        if !self.writable(){return}
        if self.recording{self.macro_tape.push(MacroAction::Paste(s.clone()));}
        self.insert_text(&s);
    }
    fn key(&mut self,out:&mut Stdout,k:KeyEvent)->io::Result<bool>{
        if k.kind==KeyEventKind::Release{return Ok(false)}
        self.age_message();
        let mapped=self.cfg.bindings.get(&key_name(k)).cloned();
        let k=match mapped {Some(Some(name))=>binding_target(&name).unwrap_or(k),Some(None)=>{self.message("Unbound key");return Ok(false)},None=>if self.cfg.modernbindings{modern_key(k)}else{k}};
        if k.modifiers.contains(KeyModifiers::ALT) && k.code==KeyCode::Char(':'){
            self.recording=!self.recording;
            if self.recording{
                self.macro_previous=Some(std::mem::take(&mut self.macro_tape));
                self.message("Recording macro");
            }else if self.macro_tape.overflow||self.macro_tape.actions.is_empty(){
                let overflow=self.macro_tape.overflow;
                self.macro_tape=self.macro_previous.take().unwrap_or_default();
                self.message(if overflow{"Macro recording limit reached; previous macro retained"}else{"Cancelled; previous macro retained"});
            }else{
                self.macro_previous=None;self.message("Macro recorded");
            }
            return Ok(false)
        }
        if k.modifiers.contains(KeyModifiers::ALT) && k.code==KeyCode::Char(';'){
            if self.recording{self.message("Finish recording first");return Ok(false)}
            if !self.writable(){return Ok(false)}
            if self.macro_tape.actions.is_empty(){self.message("Macro is empty");return Ok(false)}
            self.macro_failed=false;
            self.macro_playback=Some(self.macro_tape.actions.clone().into());
            let result=(||->io::Result<()>{
                while !self.macro_failed{
                    let Some(action)=self.macro_playback.as_mut().and_then(VecDeque::pop_front) else{break};
                    match action{
                        MacroAction::Key(key)=>{self.dispatch(out,key)?;},
                        MacroAction::Paste(text)=>self.paste_event(text),
                        MacroAction::Prompt{..}=>self.macro_failed=true,
                    }
                }
                Ok(())
            })();
            self.macro_playback=None;let failed=std::mem::take(&mut self.macro_failed);result?;
            if failed{self.error("Macro replay stopped: prompt sequence changed");}
            else{self.message("Macro replayed");}
            return Ok(false)
        }
        if self.recording {
            let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);let alt=k.modifiers.contains(KeyModifiers::ALT);
            let movement=!alt && matches!(k.code,KeyCode::Left|KeyCode::Right|KeyCode::Up|KeyCode::Down|KeyCode::Home|KeyCode::End|KeyCode::PageUp|KeyCode::PageDown)
                || alt && !ctrl && matches!(k.code,KeyCode::Insert|KeyCode::PageUp|KeyCode::PageDown|KeyCode::End|KeyCode::Delete);
            let typing=!ctrl&&!alt && matches!(k.code,KeyCode::Char(_)|KeyCode::Enter|KeyCode::Tab|KeyCode::BackTab|KeyCode::Backspace|KeyCode::Delete|KeyCode::Esc);
            let editing=match k.code{
                KeyCode::Char(c) if ctrl&&!alt=>matches!(c.to_ascii_lowercase(),'a'|'e'|'p'|'n'|'y'|'v'|'d'|'h'|'k'|'u'|'6'|']'|'f'|'w'|'b'|'_'|'\\'),
                KeyCode::Char(c) if alt&&!ctrl=>matches!(c.to_ascii_lowercase(),'a'|'6'|'^'|'j'|'{'|'}'|'3'|'w'|'z'|'q'|'"'|'\''|']'|'u'|'e'|'g'|'r'|'f'|'b'),
                _=>false
            };
            if movement||typing||editing{self.macro_tape.push(MacroAction::Key(k));}
            else {self.message("Macro supports editing, navigation and search prompts, not file or external commands");return Ok(false)}
        }
        self.dispatch(out,k)
    }
    fn dispatch(&mut self,out:&mut Stdout,k:KeyEvent)->io::Result<bool> {
        if k.kind==KeyEventKind::Release{return Ok(false)}
        self.spotlight=None;
        let ctrl=k.modifiers.contains(KeyModifiers::CONTROL);
        let alt=k.modifiers.contains(KeyModifiers::ALT);
        if !(alt && matches!(k.code,KeyCode::Char('w'|'W')) || ctrl && k.code==KeyCode::Char(']')){self.completion=None;}
        if alt {
            if ctrl&&matches!(k.code,KeyCode::Char('d'|'D')){return self.discard(out)}
            if ctrl&&matches!(k.code,KeyCode::Left|KeyCode::Right){self.horizontal_scroll(k.code==KeyCode::Left);return Ok(false)}
            if ctrl&&matches!(k.code,KeyCode::Home|KeyCode::End){self.viewport(if k.code==KeyCode::Home{"top"}else{"bottom"});return Ok(false)}
            if matches!(k.code,KeyCode::Up|KeyCode::Down){self.viewport(if k.code==KeyCode::Up{"up"}else{"down"});return Ok(false)}
            if k.code==KeyCode::End{self.cut_rest();return Ok(false)}
            match k.code{
                KeyCode::Char('H')=>{self.cfg.smart_home=!self.cfg.smart_home;self.message(if self.cfg.smart_home{"Smart Home on"}else{"Smart Home off"});return Ok(false)},
                KeyCode::Char('O')=>{self.cfg.tabs_to_spaces=!self.cfg.tabs_to_spaces;self.message(if self.cfg.tabs_to_spaces{"Tabs to spaces on"}else{"Tabs to spaces off"});return Ok(false)},
                KeyCode::Char('C')=>{self.cfg.constant_show=!self.cfg.constant_show;self.message(if self.cfg.constant_show{"Constant position on"}else{"Constant position off"});return Ok(false)},
                KeyCode::Char('Z')=>{self.cfg.zero=!self.cfg.zero;return Ok(false)},
                _=>{}
            }
            if k.code==KeyCode::Delete{
                if self.writable(){self.bmut().erase(false,true);}
                return Ok(false)
            }
            if k.code==KeyCode::Char('J'){self.justify(true);return Ok(false)}
            if k.code==KeyCode::Insert{
                self.bmut().toggle_anchor();self.message("Anchor toggled");return Ok(false)
            }
            if matches!(k.code,KeyCode::PageUp|KeyCode::PageDown){
                if let Some(at)=self.b().next_anchor(k.code==KeyCode::PageUp){self.bmut().move_to(at)}else{self.message("No anchors")}
                return Ok(false)
            }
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
                'p'=>{self.cfg.whitespacedisplay=!self.cfg.whitespacedisplay;self.message(if self.cfg.whitespacedisplay{"Whitespace display on"}else{"Whitespace display off"});},
                'i'=>{self.cfg.autoindent=!self.cfg.autoindent;self.message(if self.cfg.autoindent{"Autoindent on"}else{"Autoindent off"});},
                'h'=>{self.cfg.hardwrap=!self.cfg.hardwrap;self.message(if self.cfg.hardwrap{"Hard wrap on"}else{"Hard wrap off"});},
                'j'=>self.justify(false),
                '}'=>self.indent(false),'{' =>self.indent(true),
                '3'=>if self.writable(){let marker=self.syntax().map(|s|s.comment.clone()).unwrap_or_else(||"#".into());editing::toggle_comment(self.bmut(),&marker);},
                '<'=>self.diagnostic_move(-1),
                '>'=>self.diagnostic_move(1),
                'l'=>self.tool(out,"lint")?,
                't'=>self.tool(out,"format")?,
                '$'=>self.tool(out,"spell")?,
                'w'=>self.complete(),
                '7'=>self.block_move(true),'8'=>self.block_move(false),
                '9'|'('=>self.paragraph_move(true),'0'|')'=>self.paragraph_move(false),
                '%'=>self.viewport("cycle"),
                '-'|'_'=>self.viewport("up"),'+'|'='=>self.viewport("down"),
                'y'=>{self.syntax_hidden=!self.syntax_hidden;self.message(if self.syntax_hidden{"Syntax highlighting off"}else{"Syntax highlighting on"});},
                'k'=>{self.cfg.cut_from_cursor=!self.cfg.cut_from_cursor;self.message(if self.cfg.cut_from_cursor{"Cut from cursor on"}else{"Cut from cursor off"});},
                'm'=>{
                    if self.cfg.rawsequences{self.error("Mouse unavailable with raw sequences");}
                    else{if self.cfg.mouse{execute!(out,DisableMouseCapture)?;}else{execute!(out,EnableMouseCapture)?;}
                        self.cfg.mouse=!self.cfg.mouse;self.message(if self.cfg.mouse{"Mouse on"}else{"Mouse off"});}
                },
                'v'=>self.verbatim(out)?,
                'x'=>{self.cfg.nohelp=!self.cfg.nohelp;},
                'z' if self.zero_toggle=>{self.cfg.zero=!self.cfg.zero;},
                'z'|'"'=>{self.bmut().toggle_anchor();self.message("Anchor toggled");},
                '\''|'q'=>if let Some(at)=self.b().next_anchor(c=='q'){self.bmut().move_to(at)}else{self.message("No anchors")},
                'c'=>{self.case=!self.case;self.message(if self.case{"Case sensitive"}else{"Case insensitive"});},
                '/'=>{self.regex=!self.regex;self.message(if self.regex{"Regex search"}else{"Literal search"});},
                ']'=>{if let Some(i)=self.b().matching_bracket(&self.cfg.matchbrackets){self.bmut().move_to(i)}else{self.error("No matching bracket")}},
                'd'=>{let b=self.b();self.message(format!("{} lines, {} words, {} characters",b.lines().len(),b.string().split_whitespace().count(),b.text.len()));},
                '\\'=>self.bmut().move_to(0),
                _=>self.error("Shortcut not implemented"),
            }return Ok(false)}
        }
        if ctrl {
            if let KeyCode::Char(c)=k.code {match c.to_ascii_lowercase() {
                'x'=>return self.close(out),'g'=>self.help(out)?,
                't'=>self.tool(out,"execute")?,
                'z'=>if self.cfg.suspend&&!self.restricted{self.suspend_terminal()?;}else{self.message("Suspend disabled");},
                'o'=>{self.write(out,true)?;if self.pending_discard{self.pending_discard=false;return self.discard(out)}},'s'=>{self.write(out,false)?;},
                'f'|'w'=>self.find(out,false,true)?,'b'=>self.find(out,true,true)?,
                'r'=>self.read_file(out,self.cfg.read_new_buffer)?,'\\'=>self.replace_all(out)?,
                '_'=>self.goto(out)?,'k'=>self.cut_copy(true),
                ']'=>self.complete(),
                'u'=>if self.writable(){let s=self.clipboard.clone();self.insert_text(&s);},
                'a'=>{let b=self.bmut();let n=b.line_start(b.cursor);b.move_to(n)},
                'e'=>{let b=self.bmut();let n=b.line_end(b.cursor);b.move_to(n)},
                'p'=>self.vertical(-1),'n'=>self.vertical(1),
                'y'|'v'=>{let n=terminal::size().map_or(20,|(_,h)|layout(&self.cfg,h as usize).body.saturating_sub(1).max(1)) as isize;self.vertical(if c=='y'{-n}else{n})},
                'd'=>if self.writable(){let zap=self.cfg.zap;self.bmut().erase(false,zap)},
                'h'=>if self.writable(){let zap=self.cfg.zap;self.bmut().erase(true,zap)},
                'c'=>{let (r,c)=self.b().location();self.message(format!("Line {}, column {}",r+1,c+1));},
                'l'=>if !k.modifiers.contains(KeyModifiers::SHIFT){self.viewport("center");},'6'=>{let b=self.bmut();b.mark=if b.mark.is_some(){None}else{Some(b.cursor)};},
                _=>self.error("Shortcut not implemented"),
            }return Ok(false)}
        }
        match k.code {
            KeyCode::Left|KeyCode::Right|KeyCode::Up|KeyCode::Down|KeyCode::Home|KeyCode::End|KeyCode::PageUp|KeyCode::PageDown=>self.move_cursor(k),
            KeyCode::Esc=>self.bmut().mark=None,
            KeyCode::Backspace=>if self.writable(){
                if ctrl && self.b().selection().is_none(){let b=self.b();let start=b.word_left(|c|word_char(c,self.cfg.wordbounds,&self.cfg.wordchars));let end=b.cursor;self.bmut().replace(start..end,vec![]);}
                else{let zap=self.cfg.zap;self.bmut().erase(true,zap)}
            },
            KeyCode::Delete=>if self.writable(){
                if ctrl && self.b().selection().is_none(){let b=self.b();let start=b.cursor;let end=b.word_right(|c|word_char(c,self.cfg.wordbounds,&self.cfg.wordchars),self.cfg.afterends);self.bmut().replace(start..end,vec![]);}
                else{let zap=self.cfg.zap;self.bmut().erase(false,zap)}
            },
            KeyCode::Enter=>if self.writable(){
                let indent=if self.cfg.autoindent {let b=self.b();b.text[b.line_start(b.cursor)..b.cursor].iter().take_while(|&&c|c==' '||c=='\t').collect::<String>()}else{String::new()};
                self.bmut().insert(&format!("\n{indent}"));
            },
            KeyCode::BackTab=>self.indent(true),
            KeyCode::Tab=>if self.writable(){if self.b().selection().is_some_and(|r|self.b().line_start(r.start)!=self.b().line_start(r.end)){self.indent(false);}else if let Some(tab)=self.syntax().and_then(|s|s.tabgives.clone()){self.insert_text(&tab);}else if self.cfg.tabs_to_spaces{let b=self.b();let n=width(&b.text[b.line_start(b.cursor)..b.cursor],self.cfg.tabsize);let s=" ".repeat(self.cfg.tabsize-n%self.cfg.tabsize);self.bmut().insert(&s);}else{self.bmut().insert("\t");}},
            KeyCode::Char(c) if !c.is_control()=>if self.writable(){let mut s=[0;4];self.insert_typed(c.encode_utf8(&mut s));},
            _=>{}
        }
        Ok(false)
    }
}
pub fn run(buffers:Vec<Buffer>,cfg:Config,restricted:bool,initial_search:Option<(String,bool)>,startup_notice:Option<String>)->io::Result<()> {
    let stop=Arc::new(AtomicBool::new(false));
    let suspend=Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    signal_hook::flag::register(signal_hook::consts::SIGTSTP,Arc::clone(&suspend))?;
    #[cfg(unix)]
    for sig in [signal_hook::consts::SIGTERM,signal_hook::consts::SIGHUP,signal_hook::consts::SIGINT] {
        signal_hook::flag::register(sig,Arc::clone(&stop))?;
    }
    let session=Session::enter(cfg.mouse,cfg.preserve)?;
    let mut out=io::stdout();
    let search_history=if cfg.historylog{state::history(false)}else{Vec::new()};
    let replace_history=if cfg.historylog{state::history(true)}else{Vec::new()};
    let command_history=if cfg.historylog{state::commands()}else{Vec::new()};
    let (last_search,search_backwards)=initial_search.unwrap_or_else(||(search_history.first().cloned().unwrap_or_default(),false));
    let case=cfg.case;let regex=cfg.regex;let zero_toggle=cfg.zero;
    let mut app=App{buffers,active:0,cfg,restricted,clipboard:String::new(),status:String::new(),status_error:false,pending_discard:false,status_since:Instant::now(),status_keys:0,zero_toggle,syntax_hidden:false,cycle_aim:0,last_search,case,regex,search_history,replace_history,command_history,search_backwards,search_replace:false,whole_word:false,spotlight:None,diagnostics:Vec::new(),diagnostic_origin:None,diagnostic_index:0,stop,suspend,recording:false,macro_tape:MacroTape::default(),macro_previous:None,macro_playback:None,macro_failed:false,completion:None,visual_cache:None,color_cache:None};
    if let Some(notice)=startup_notice{app.message(notice);}
    let result=(||->io::Result<()>{
        loop {
            app.render(&mut out)?;
            match app.next_event()? {
                Event::Key(k)=>{if app.key(&mut out,k)?{return Ok(())}},
                Event::Paste(s)=>app.paste_event(s),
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
            for b in app.buffers.iter().filter(|b|b.dirty()&&!b.is_fifo()) {
                match storage::emergency_scoped(b,app.cfg.operatingdir.as_deref()){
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
    #[test] fn signed_startup_coordinates_use_display_columns(){
        let mut b=Buffer::from_text("top\n\t猫e\u{301}\nend");
        goto_position(&mut b,2,5,4);assert_eq!(b.location(),(1,1));
        goto_position(&mut b,2,6,4);assert_eq!(b.location(),(1,1));
        goto_position(&mut b,-2,-1,4);assert_eq!(b.location(),(1,4));
        goto_position(&mut b,-1,-2,4);assert_eq!(b.location(),(2,2));
        goto_position(&mut b,-999,-999,4);assert_eq!(b.location(),(0,0));
    }
    #[test] fn visible_whitespace_preserves_display_width(){
        assert_eq!(edit_glyph("\t",2,8,true,['>','.']),(">     ".into(),6));
        assert_eq!(edit_glyph(" ",0,8,true,['>','.']),(".".into(),1));
        assert_eq!(edit_glyph("\t",2,8,false,['>','.']),("      ".into(),6));
        assert_eq!(edit_glyph("猫",0,8,true,['>','.']),("猫".into(),2));
        assert_eq!(binding_target("anchor").unwrap().code,KeyCode::Insert);
        assert_eq!(binding_target("nextanchor").unwrap().code,KeyCode::PageDown);
    }
    #[test] fn control_characters_are_visible_not_executed() {assert_eq!(clip("\x1b[2J",20),"^[[2J");}
    #[test] fn soft_wrap_rows_and_cursor() {
        let b=Buffer::from_text("abcdef\nxy");
        let rows=display_rows(&b,&b.lines(),3,8,true,false);
        assert_eq!(rows.iter().map(|r|r.range.clone()).collect::<Vec<_>>(),vec![0..3,3..6,6..6,7..9]);
        assert_eq!(screen_cursor(&rows,0,3),1);
        assert_eq!(screen_cursor(&rows,0,6),2);
    }
    #[test] fn visual_rows_at_blanks_and_layout(){
        let b=Buffer::from_text("one two");
        let rows=display_rows(&b,&b.lines(),5,8,true,true);
        assert_eq!(rows.iter().map(|r|r.range.clone()).collect::<Vec<_>>(),vec![0..4,4..7]);
        let mut cfg=Config::default();assert_eq!(layout(&cfg,30),Layout{top:1,body:26,status:27,help:true});
        cfg.nohelp=true;cfg.emptyline=true;assert_eq!(layout(&cfg,30),Layout{top:2,body:27,status:29,help:false});
        cfg.minibar=true;assert_eq!(layout(&cfg,30),Layout{top:0,body:29,status:29,help:false});
    }
    #[test] fn terminal_options_layout_and_mapping(){
        let mut cfg=Config::default();cfg.zero=true;cfg.nohelp=true;
        assert_eq!(layout(&cfg,30),Layout{top:0,body:30,status:29,help:false});
        assert_eq!(layout_for(&cfg,30,true).body,29);
        assert_eq!(message_keys(&cfg),1);cfg.quickblank=true;assert_eq!(message_delay(&cfg),Duration::from_millis(800));
        cfg.zero=false;cfg.constant_show=true;assert_eq!(message_keys(&cfg),20);
        assert_eq!(line_left(false,true,false,42,0),0);assert_eq!(line_left(false,true,true,42,0),42);
        assert_eq!(horizontal_offset(105,0,100,true),50);assert_eq!(horizontal_offset(150,0,100,true),100);assert_eq!(horizontal_offset(105,0,100,false),6);
        assert_eq!(modern_key(KeyEvent::new(KeyCode::Char('q'),KeyModifiers::CONTROL)).code,KeyCode::Char('x'));
        assert_eq!(modern_key(KeyEvent::new(KeyCode::Char('z'),KeyModifiers::CONTROL)).modifiers,KeyModifiers::ALT);
    }
    #[test] fn custom_word_motion(){
        let mut b=Buffer::from_text("foo-bar baz");let word=|c|word_char(c,false,"-");
        assert_eq!(b.word_right(word,true),7);assert_eq!(b.word_right(word,false),8);
        b.move_to(8);assert_eq!(b.word_left(word),0);
        assert!(word_char('.',true,""));
    }
    #[test] fn history_completion_cycles_matching_prefixes(){
        let h=vec!["alpha-two".into(),"unrelated".into(),"alpha-one".into()];
        assert_eq!(complete_history(&h,"alpha-","alpha-",None),Some(0));
        assert_eq!(complete_history(&h,"alpha-","alpha-two",Some(0)),Some(2));
        assert_eq!(complete_history(&h,"alpha-","alpha-one",Some(2)),Some(0));
        assert_eq!(complete_history(&h,"alpha-two","alpha-two",None),None);
        assert_eq!(complete_history(&[],"a","a",None),None);
        assert_eq!(complete_history(&h,"","",None),None);
    }
    #[test] fn prompt_graphemes_and_word_motion(){
        let s:Vec<_>="one e\u{301}two 👩‍💻".chars().collect();
        assert_eq!(prompt_move(&s,6,true,false,false,""),4);
        assert_eq!(prompt_move(&s,4,false,false,false,""),6);
        assert_eq!(prompt_move(&s,0,false,true,false,""),4);
        assert_eq!(prompt_move(&s,4,false,true,true,""),9);
        assert_eq!(prompt_move(&s,9,true,true,false,""),4);
        assert_eq!(prompt_move(&s,s.len(),true,false,false,""),10);
    }
    #[test] fn browser_search_wraps_and_matches_basename(){
        let choices=vec![(PathBuf::from("/tmp/parent"),true),(PathBuf::from("/tmp/parent/One.txt"),false),(PathBuf::from("/tmp/parent/Other.txt"),false)];
        assert_eq!(browser_match(&choices,2,true,"TXT",false),Some(1));
        assert_eq!(browser_match(&choices,1,true,"TXT",true),Some(2));
        assert_eq!(browser_match(&choices,1,true,"one",false),Some(1));
        assert_eq!(browser_match(&choices,0,true,"parent",false),None);
        assert_eq!(browser_match(&choices,2,true,"..",false),Some(0));
        assert_eq!(browser_match(&[],0,false,"one",false),None);
    }
    #[test] fn filename_completion_common_prefix_and_directory(){
        let choices=vec![(PathBuf::from("/tmp/猫-alpha"),false),(PathBuf::from("/tmp/猫-beta"),false)];
        assert_eq!(filename_completion("~/猫",&choices),Some(("~/猫-".into(),vec!["猫-alpha".into(),"猫-beta".into()])));
        assert_eq!(filename_completion("./di",&[(PathBuf::from("/tmp/dir"),true)]),Some(("./dir/".into(),vec![])));
        assert_eq!(filename_completion("x",&[]),None);
    }
    #[test] fn file_list_includes_dotfiles_and_sorts_case_insensitively(){
        let dir=tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".hidden"),"").unwrap();
        std::fs::write(dir.path().join("Z"),"").unwrap();
        std::fs::write(dir.path().join("a"),"").unwrap();
        std::fs::create_dir(dir.path().join("dir")).unwrap();
        let input=format!("{}/",dir.path().display());
        let names:Vec<_>=file_choices(&input,None,None).unwrap().iter().map(|(p,_)|browser_name(p,false)).collect();
        assert_eq!(names,vec!["dir",".hidden","a","Z"]);
        assert_eq!(file_choices("d",None,Some(dir.path())).unwrap().len(),1);
    }
    #[cfg(unix)]
    #[test] fn filename_completion_keeps_link_name_and_checks_scope(){
        let dir=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("real"),"").unwrap();
        std::fs::write(outside.path().join("real"),"").unwrap();
        std::os::unix::fs::symlink(dir.path().join("real"),dir.path().join("alias")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("real"),dir.path().join("escape")).unwrap();
        let root=std::fs::canonicalize(dir.path()).unwrap();
        let choices=file_choices("a",Some(&root),Some(&root)).unwrap();
        assert_eq!(filename_completion("a",&choices).unwrap().0,"alias");
        assert!(file_choices("e",Some(&root),Some(&root)).unwrap().is_empty());
    }
    #[test] fn macro_tape_bounds_include_prompt_answers(){
        let modes=SearchModes{case:false,regex:false,backwards:false,replace:false,whole_word:false};
        let mut tape=MacroTape::default();
        tape.push(MacroAction::Prompt{kind:MacroPrompt::Goto,answer:Some("2,1".into()),modes});
        assert_eq!(tape.bytes,3);
        tape.push(MacroAction::Paste("x".repeat(1024*1024)));
        assert!(tape.overflow);assert_eq!(tape.actions.len(),1);
        let mut tape=MacroTape::default();
        for _ in 0..10000{tape.push(MacroAction::Key(KeyEvent::new(KeyCode::Left,KeyModifiers::NONE)));}
        assert!(!tape.overflow);
        tape.push(MacroAction::Prompt{kind:MacroPrompt::Goto,answer:None,modes});
        assert!(tape.overflow);assert_eq!(tape.actions.len(),10000);
        assert!(MacroPrompt::from_label("File Name to Write: ").is_none());
    }
    #[test] fn grapheme_display_width(){
        let chars="👨‍👩‍👧‍👦e\u{301}".chars().collect::<Vec<_>>();
        assert_eq!(width(&chars,8),3);
        assert_eq!(clip("👨‍👩‍👧‍👦x",2),"👨‍👩‍👧‍👦");
    }
    #[test] fn wide_and_tab_cells() {assert_eq!(width(&['猫','\t','x'],8),9);}
}
