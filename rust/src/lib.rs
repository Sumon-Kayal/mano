// SPDX-License-Identifier: GPL-3.0-or-later
// Mano: experimental Rust implementation of the GNU nano-derived editor.
mod buffer;
mod config;
mod editing;
mod external;
mod syntax;
mod posix;
mod storage;
mod state;
mod ui;
use config::Config;
use std::{env,io::{self,IsTerminal,Read},path::PathBuf,process::ExitCode};

const HELP:&str="Mano 9.3-rust (experimental)\nUsage: mano [OPTIONS] [[+LINE[,COLUMN] | +[cCrR]/TEXT | +[cCrR]?TEXT] FILE]...\n\
  -h, --help           Show help\n  -V, --version        Show version\n\
  -I, --ignorercfiles   Ignore manorc files\n  -f, --rcfile FILE     Read only this configuration\n\
  -l, --linenumbers    Show line numbers\n\
  -x, --nohelp         Hide shortcut rows\n\
  -K, --rawsequences   Use direct escape decoding and disable mouse capture\n\
  -U, --quickblank     Clear status messages sooner\n\
  -d, --rebinddelete   Swap Delete and Backspace\n\
  -p, --preserve       Preserve Ctrl-S/Ctrl-Q terminal flow control\n\
  -0, --zero           Hide title, status and shortcut rows\n\
  -1, --solosidescroll Scroll only the current line horizontally\n\
  -/, --modernbindings Use modern editing shortcuts\n\
  -e, --emptyline      Leave a blank line below the title\n\
  -_, --minibar        Use a compact bottom information bar\n\
  -q, --indicator      Show viewport scrollbar\n\
  -J, --guidestripe N  Show a width guide\n\
  -j, --jumpyscrolling Scroll by half a window\n\
  -a, --atblanks       Soft wrap at whitespace\n\
  -%, --stateflags     Show active editing modes\n\
  -D, --boldtext       Use bold interface labels\n\
  -g, --showcursor     Show cursor in browser and help\n\
  -W, --wordbounds     Treat punctuation as part of words\n\
  -X, --wordchars CHARS Additional word characters\n\
  -y, --afterends      Stop word movement at word ends\n\
  -@, --colonparsing   Accept existing filename:line[:column]\n  -i, --autoindent     Auto-indent new lines\n\
  -E, --tabstospaces    Convert inserted tabs to spaces\n  -T, --tabsize N      Set tab width (1-32)\n\
  -B, --backup         Save original file to filename~ (never overwrite a backup)\n\
  -C, --backupdir DIR  Store uniquely numbered backups in DIR with -B\n\
  -n, --noread         Start with empty named buffers; confirm regular-file replacement\n\
  -o, --operatingdir DIR  Limit editor file operations to DIR and its children\n\
  -M, --trimblanks     Remove trailing blanks on wrapping and justification\n\
  -O, --bookstyle      Start paragraphs at indented lines\n\
  -Q, --quotestr REGEX  Match prefixes for wrapping and justification\n\
  -v, --view           Read-only mode\n  -R, --restricted     Edit only files named at startup\n\
  -S, --softwrap       Display long lines on multiple rows\n\
  -b, --breaklonglines  Hard-wrap long lines while typing\n\
  -r, --fill N         Wrap/justify at N columns; N <= 0 is relative to terminal width\n\
  -m, --mouse          Enable mouse input\n\
  -Y, --syntax NAME    Select syntax highlighting (none disables)\n\
  -!, --magic          Try file-type detection for unmatched syntax\n\
  -G, --locking        Use advisory Mano sidecar locks\n\
  -P, --positionlog    Save and restore cursor positions\n\
  -H, --historylog     Save search, replacement and command histories\n\
      --casesensitive  Start with case-sensitive search\n\
  --regexp             Start with regular-expression search\n\
      --suspendable    Enable Ctrl-Z terminal suspension\n\
  -z, --listsyntaxes   List available syntax names\n\
  -A, --smarthome      Home alternates between indentation and line start\n\
  -F, --newbuffer      Read files into new buffers by default\n\
  -k, --cutfromcursor  Cut from cursor to line end\n\
  -c, --constantshow   Always show cursor position\n\
  -t, --saveonexit     Save changes on exit without confirmation\n\
  -N, --noconvert      Do not normalize DOS/Mac line endings on read\n\
  -u, --unix           Save files in Unix newline format\n\
  -w, --nowrap         Disable hard wrapping\n\
  -L, --nonewlines     Do not add a final newline\n\
      --whitespacedisplay Show visible whitespace markers\n\
  -Z, --zap            Delete marked regions with Backspace/Delete\n\
  -s, --speller CMD    External spelling-list command\n\
  --no-cat             Disable the cat background\n  --                   End option processing\n\
  -                    Read UTF-8 text from standard input\n\
  +LINE[,COLUMN]       Start at a position; negative values count from the end\n\
  +                    Start on the last line (before a filename)\n\
  +/TEXT, +?TEXT       Start at the first or last matching text\n\
                       Prefix / or ? with c/C (case), r/R (regex) to enable/disable\n";

#[derive(Debug,PartialEq,Eq)]
enum Startup {
    Position(isize,isize),
    Search{term:String,backward:bool,case:Option<bool>,regex:Option<bool>},
}
#[derive(Debug)]
struct Input { path:PathBuf, start:Option<Startup> }
fn parse_pos(s:&str)->Option<(isize,isize)> {
    let s=s.strip_prefix('+')?;
    if s.is_empty(){return Some((-1,0))}
    parse_coordinates(s)
}
fn parse_coordinates(s:&str)->Option<(isize,isize)>{
    let s=s.trim();
    if s.is_empty(){return None}
    let (a,b)=s.split_once([',','.',':']).unwrap_or((s,"0"));
    let row=if a.trim().is_empty(){0}else{a.trim().parse::<isize>().ok()?};
    Some((row,b.trim().parse::<isize>().ok()?))
}
fn parse_startup(arg:&str)->Result<Option<Startup>,String>{
    if let Some((line,column))=parse_pos(arg){return Ok(Some(Startup::Position(line,column)))}
    let Some(s)=arg.strip_prefix('+')else{return Ok(None)};
    let mut case=None;let mut regex=None;
    for (i,c) in s.char_indices(){
        match c{
            'c'|'C'=>case=Some(c=='c'),
            'r'|'R'=>regex=Some(c=='r'),
            '/'|'?'=>{
                let term=&s[i+1..];
                if term.is_empty(){return Err("Empty startup search".into())}
                return Ok(Some(Startup::Search{term:term.to_owned(),backward:c=='?',case,regex}));
            }
            _=>return Ok(None),
        }
    }
    Ok(None)
}
fn startup_search(b:&mut buffer::Buffer,term:&str,backward:bool,case:bool,regex:bool)->Result<bool,String>{
    b.move_to(0);
    let text=b.string();
    let matches=posix::search_matches(term,&text,case,regex)?;
    let found=if backward{matches.last()}else{matches.first()};
    if let Some(m)=found{b.move_to(text[..m.range().start].chars().count());}
    Ok(found.is_some())
}
fn parse_colon_path(path:&std::path::Path)->Option<(PathBuf,(usize,usize))>{
    // Prefer literal existing filenames, including filenames containing colons.
    if path.exists(){return None}
    let s=path.to_str()?;let (prefix,n)=s.rsplit_once(':')?;
    let number=n.parse::<usize>().ok()?.checked_sub(1)?;
    if std::path::Path::new(prefix).is_file(){return Some((PathBuf::from(prefix),(number,0)))}
    let (prefix,line)=prefix.rsplit_once(':')?;
    let line=line.parse::<usize>().ok()?.checked_sub(1)?;
    std::path::Path::new(prefix).is_file().then(||(PathBuf::from(prefix),(line,number)))
}
// Split combined short switches and attached values without interpreting a
// following option argument as another switch.
fn normalize_args(raw:impl IntoIterator<Item=String>)->Vec<String>{
    let mut result=Vec::new();let mut options=true;let mut value=false;
    for arg in raw{
        if !options || value{result.push(arg);value=false;continue}
        if arg=="--"{options=false;result.push(arg);continue}
        if arg.starts_with("--"){
            if let Some((name,v))=arg.split_once('='){
                if matches!(name,"--rcfile"|"--tabsize"|"--syntax"|"--fill"|"--speller"|"--wordchars"|"--guidestripe"|"--backupdir"|"--operatingdir"|"--quotestr"){
                    result.push(name.to_owned());result.push(v.to_owned());continue
                }
            }
            value=matches!(arg.as_str(),"--rcfile"|"--tabsize"|"--syntax"|"--fill"|"--speller"|"--wordchars"|"--guidestripe"|"--backupdir"|"--operatingdir"|"--quotestr");
            result.push(arg);continue
        }
        if let Some(s)=arg.strip_prefix('-').filter(|s|!s.is_empty()){
            for (i,c) in s.char_indices(){
                result.push(format!("-{c}"));
                if matches!(c,'f'|'T'|'Y'|'r'|'s'|'X'|'J'|'C'|'o'|'Q'){
                    let tail=&s[i+c.len_utf8()..];
                    if tail.is_empty(){value=true}else{result.push(tail.to_owned())}
                    break
                }
            }
        }else{result.push(arg);}
    }
    result
}
fn run(force_restricted:bool)->Result<(),Box<dyn std::error::Error>> {
    let args=normalize_args(env::args().skip(1));
    let mut cfg=Config::default();
    let mut restricted=force_restricted;
    let mut options=true;
    let mut ignore=false;
    let mut rc=None;
    let mut i=0;
    // Inspect configuration options first, so explicit CLI settings win.
    while i<args.len() {
        if args[i]=="--" {break}
        match args[i].as_str() {
            "-I"|"--ignorercfiles"=>ignore=true,
            "-f"|"--rcfile"=>{i+=1;rc=Some(args.get(i).ok_or("Missing configuration filename")?.clone());},
            "-T"|"--tabsize"|"-Y"|"--syntax"|"-r"|"--fill"|"-s"|"--speller"|"-X"|"--wordchars"|"-J"|"--guidestripe"|"-C"|"--backupdir"|"-o"|"--operatingdir"|"-Q"|"--quotestr"=>{i+=1;}
            _=>{}
        }
        i+=1;
    }
    if !ignore {
        if let Some(p)=rc {cfg.read(&storage::expand(&p))?;}
        else {cfg.defaults_from_disk()?;}
    }
    let mut inputs=Vec::new();
    let mut next_pos=None;
    i=0;
    while i<args.len() {
        let arg=&args[i];
        if options && arg=="--" {options=false;i+=1;continue}
        if options {
            match arg.as_str() {
                "-h"|"--help"=>{print!("{HELP}");return Ok(())}
                "-V"|"--version"=>{println!("Mano 9.3-rust (experimental native Rust port)");return Ok(())}
                "-I"|"--ignorercfiles"=>{},
                "-f"|"--rcfile"=>{i+=1;}
                "-l"|"--linenumbers"=>cfg.numbers=true,
                "-x"|"--nohelp"=>cfg.nohelp=true,
                "-K"|"--rawsequences"=>cfg.rawsequences=true,
                "-U"|"--quickblank"=>cfg.quickblank=true,
                "-d"|"--rebinddelete"=>cfg.rebinddelete=true,
                "-p"|"--preserve"=>cfg.preserve=true,
                "-0"|"--zero"=>cfg.zero=true,
                "-1"|"--solosidescroll"|"--solo"=>cfg.solosidescroll=true,
                "-/"|"--modernbindings"=>cfg.modernbindings=true,
                "-e"|"--emptyline"=>cfg.emptyline=true,
                "-_"|"--minibar"=>cfg.minibar=true,
                "-q"|"--indicator"=>cfg.indicator=true,
                "-j"|"--jumpyscrolling"=>cfg.jumpy=true,
                "-a"|"--atblanks"=>cfg.atblanks=true,
                "-%"|"--stateflags"=>cfg.stateflags=true,
                "-D"|"--boldtext"=>cfg.boldtext=true,
                "-g"|"--showcursor"=>cfg.showcursor=true,
                "-W"|"--wordbounds"=>cfg.wordbounds=true,
                "-y"|"--afterends"=>cfg.afterends=true,
                "-@"|"--colonparsing"=>cfg.colonparsing=true,
                "-X"|"--wordchars"=>{i+=1;cfg.wordchars=args.get(i).ok_or("Missing word characters")?.clone();},
                "-J"|"--guidestripe"=>{i+=1;cfg.guidestripe=Some(args.get(i).and_then(|s|s.parse::<usize>().ok()).filter(|n|(1..=4096).contains(n)).ok_or("Invalid guide column")?);},
                "-i"|"--autoindent"=>cfg.autoindent=true,
                "-E"|"--tabstospaces"=>cfg.tabs_to_spaces=true,
                "-B"|"--backup"=>cfg.backup=true,
                "-C"|"--backupdir"=>{i+=1;cfg.backupdir=Some(storage::expand(args.get(i).filter(|s|!s.is_empty()).ok_or("Missing backup directory")?));},
                "-o"|"--operatingdir"=>{i+=1;cfg.operatingdir=Some(storage::expand(args.get(i).filter(|s|!s.is_empty()).ok_or("Missing operating directory")?));},
                "-Q"|"--quotestr"=>{i+=1;cfg.quotestr=Some(posix::Pattern::new(args.get(i).ok_or("Missing quote regex")?,false).map_err(|e|format!("Invalid quotestr: {e}"))?);},
                "-n"|"--noread"=>cfg.noread=true,
                "-M"|"--trimblanks"=>cfg.trimblanks=true,
                "-O"|"--bookstyle"=>cfg.bookstyle=true,
                "-v"|"--view"=>cfg.view=true,
                "-R"|"--restricted"=>restricted=true,
                "--no-cat"=>cfg.cat=false,
                "-S"|"--softwrap"=>cfg.softwrap=true,
                "-b"|"--breaklonglines"=>cfg.hardwrap=true,
                "-m"|"--mouse"=>cfg.mouse=true,
                "-!"|"--magic"=>cfg.magic=true,
                "-G"|"--locking"=>cfg.locking=true,
                "-P"|"--positionlog"=>cfg.positionlog=true,
                "-H"|"--historylog"=>cfg.historylog=true,
                "--casesensitive"=>cfg.case=true,
                "--regexp"=>cfg.regex=true,
                "--suspendable"=>cfg.suspend=true,
                "-z"|"--listsyntaxes"=>{let mut names=cfg.syntaxes.iter().map(|s|s.name.as_str()).collect::<Vec<_>>();names.sort_unstable();names.dedup();for name in names{println!("{name}");}return Ok(())},
                "-A"|"--smarthome"=>cfg.smart_home=true,
                "-F"|"--newbuffer"|"--multibuffer"=>cfg.read_new_buffer=true,
                "-k"|"--cutfromcursor"=>cfg.cut_from_cursor=true,
                "-c"|"--constantshow"=>cfg.constant_show=true,
                "-t"|"--saveonexit"=>cfg.save_on_exit=true,
                "-N"|"--noconvert"=>cfg.no_convert=true,
                "-u"|"--unix"=>cfg.unix_output=true,
                "-w"|"--nowrap"=>cfg.hardwrap=false,
                "-L"|"--nonewlines"=>cfg.nonewlines=true,
                "-Z"|"--zap"=>cfg.zap=true,
                "--whitespacedisplay"=>cfg.whitespacedisplay=true,
                "-s"|"--speller"=>{i+=1;cfg.speller=Some(args.get(i).ok_or("Missing speller command")?.clone());},
                "-Y"|"--syntax"=>{i+=1;cfg.syntax_name=Some(args.get(i).ok_or("Missing syntax name")?.clone());},
                "-r"|"--fill"=>{i+=1;cfg.fill=args.get(i).and_then(|s|Config::parse_fill(s)).ok_or("Invalid fill width (-4096 to 4096)")?;},
                "-T"|"--tabsize"=>{
                    i+=1;cfg.tabsize=args.get(i).and_then(|s|s.parse::<usize>().ok())
                        .filter(|n|(1..=32).contains(n)).ok_or("Invalid tab size")?;
                }
                _=>{
                    if let Some(p)=if arg=="+" && i+1==args.len(){None}else{parse_startup(arg)?} {next_pos=Some(p);}
                    else if arg.starts_with('-') && arg!="-" {return Err(format!("Unknown option: {arg}").into())}
                    else {inputs.push(Input{path:storage::expand(arg),start:next_pos.take()});}
                }
            }
        } else {inputs.push(Input{path:storage::expand(arg),start:next_pos.take()});}
        i+=1;
    }
    if next_pos.is_some() {return Err("Position requires a filename".into())}
    if cfg.rawsequences{cfg.mouse=false;}
    if cfg.modernbindings{cfg.preserve=false;}
    if cfg.zero{cfg.nohelp=true;}
    if restricted {cfg.backup=false;cfg.backupdir=None;cfg.historylog=false;cfg.positionlog=false;cfg.locking=false;cfg.magic=false;cfg.suspend=false;}
    if let Some(dir)=cfg.operatingdir.take(){
        let dir=std::fs::canonicalize(dir)?;
        if !dir.is_dir(){return Err("Operating directory is not a directory".into())}
        env::set_current_dir(&dir)?;
        cfg.operatingdir=Some(dir);
        // State logs and external commands may otherwise access files outside the directory.
        cfg.historylog=false;cfg.positionlog=false;cfg.magic=false;
    }
    if let Some(dir)=cfg.backupdir.take(){
        let dir=storage::scoped_path(&dir,cfg.operatingdir.as_deref())?;
        if !dir.is_dir(){return Err("Backup directory is not a directory".into())}
        cfg.backupdir=Some(dir);
    }
    if cfg.quotestr.is_none(){
        cfg.quotestr=Some(posix::Pattern::new("^([ \t]*([!#%:;>|}]|//))+",false)?);
    }
    if !cfg.warnings.is_empty() {for warning in cfg.warnings.iter().take(20) {eprintln!("mano: {warning}");}}
    if let Some(name)=&cfg.syntax_name {if name!="none" && !cfg.syntaxes.iter().any(|s|&s.name==name){return Err(format!("Unknown syntax: {name}").into())}}
    let mut buffers=Vec::new();
    let mut stdin_used=false;
    let mut initial_search=None;
    let mut startup_notice=None;
    for mut input in inputs {
        let mut colon_position=None;
        if cfg.colonparsing && input.start.is_none(){if let Some((path,pos))=parse_colon_path(&input.path){input.path=path;colon_position=Some(pos);}}
        let mut b=if input.path==PathBuf::from("-") {
            if restricted || cfg.operatingdir.is_some() || cfg.noread || stdin_used || io::stdin().is_terminal() {
                return Err("Standard input is unavailable or restricted".into());
            }
            stdin_used=true;
            let mut s=String::new();io::stdin().read_to_string(&mut s)?;
            let mut b=buffer::Buffer::default();b.insert(&s);b
         } else {
            let path=storage::scoped_path(&input.path,cfg.operatingdir.as_deref())?;
            if cfg.noread{storage::open_unread(&path)?}else{storage::open_with_conversion(&path,!cfg.no_convert)?}
        };
        if cfg.unix_output {b.crlf=false;b.cr=false;}
        if cfg.magic {detect_magic(&mut b);}
        if cfg.locking && !cfg.view && !b.is_fifo() {if let Some(path)=&b.path {b.lock=Some(storage::lock(path)?);}}
        let pos=colon_position.or_else(||if cfg.positionlog {b.path.as_deref().and_then(state::position)}else{None});
        if let Some((row,col))=pos {b.goto(row,col);}
        match input.start{
            Some(Startup::Position(line,column))=>{
                b.move_to(0);
                ui::goto_position(&mut b,line,column,cfg.tabsize);
            }
            Some(Startup::Search{term,backward,case,regex})=>{
                if let Some(v)=case{cfg.case=v}
                if let Some(v)=regex{cfg.regex=v}
                let notice=match startup_search(&mut b,&term,backward,cfg.case,cfg.regex){
                    Ok(true)=>None,
                    Ok(false)=>Some("Startup search: not found".to_owned()),
                    Err(e)=>Some(format!("Startup search: {e}")),
                };
                if notice.is_some(){startup_notice=notice}
                initial_search=Some((term,backward));
            }
            None=>{}
        }
        buffers.push(b);
    }
    if buffers.is_empty() {
        if restricted {return Err("Restricted mode requires a filename".into())}
        buffers.push(buffer::Buffer::default());
    }
    if !io::stdout().is_terminal() {return Err("An interactive terminal is required".into())}
    ui::run(buffers,cfg,restricted,initial_search,startup_notice)?;
    Ok(())
}
pub(crate) fn detect_magic(b:&mut buffer::Buffer){
    if let Some(bytes)=b.disk.as_deref(){
        if let Ok(r)=external::run_bytes("file -b",bytes,b.path.as_deref(),true){
            if r.success{b.magic=Some(r.stdout.trim().to_owned());}
        }
    }
}
pub fn entry(restricted:bool)->ExitCode {
    match run(restricted) {Ok(())=>ExitCode::SUCCESS,Err(e)=>{eprintln!("mano: {e}");ExitCode::FAILURE}}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn combined_short_options_and_values(){
        let raw=["-ixJ80","-X","-","--syntax=rust","--","-literal"];
        assert_eq!(normalize_args(raw.into_iter().map(str::to_owned)),vec!["-i","-x","-J","80","-X","-","--syntax","rust","--","-literal"]);
    }
    #[test] fn colon_paths_prefer_existing_files(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("note");
        std::fs::write(&p,"abc").unwrap();
        let candidate=PathBuf::from(format!("{}:2:3",p.display()));
        assert_eq!(parse_colon_path(&candidate),Some((p.clone(),(1,2))));
        std::fs::write(&candidate,"literal").unwrap();assert_eq!(parse_colon_path(&candidate),None);
        assert_eq!(parse_colon_path(&d.path().join("new:2")),None);
    }
    #[test] fn positions() {
        assert_eq!(parse_pos("+12,3"),Some((12,3)));
        assert_eq!(parse_pos("+-2,-1"),Some((-2,-1)));
        assert_eq!(parse_pos("+"),Some((-1,0)));
        assert_eq!(parse_pos("+,5"),Some((0,5)));
        assert_eq!(parse_pos("+x"),None);
    }
    #[test] fn startup_search_modes_and_utf8_positions(){
        assert_eq!(parse_startup("+cR?cat").unwrap(),Some(Startup::Search{term:"cat".into(),backward:true,case:Some(true),regex:Some(false)}));
        assert!(parse_startup("+/").is_err());
        assert_eq!(parse_startup("+filename").unwrap(),None);
        let mut b=buffer::Buffer::from_text("猫 Cat cat");
        assert!(startup_search(&mut b,"cat",false,false,false).unwrap());assert_eq!(b.cursor,2);
        assert!(startup_search(&mut b,"c.t",true,true,true).unwrap());assert_eq!(b.cursor,6);
        assert!(!startup_search(&mut b,"missing",false,false,false).unwrap());assert_eq!(b.cursor,0);
        assert!(startup_search(&mut b,"[",false,false,true).is_err());
    }
}
