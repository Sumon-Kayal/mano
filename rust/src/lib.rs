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

const HELP:&str="Mano 9.3-rust (experimental)\nUsage: mano [OPTIONS] [[+LINE[,COLUMN]] FILE]...\n\
  -h, --help           Show help\n  -V, --version        Show version\n\
  -I, --ignorercfiles   Ignore manorc files\n  -f, --rcfile FILE     Read only this configuration\n\
  -l, --linenumbers    Show line numbers\n  -i, --autoindent     Auto-indent new lines\n\
  -E, --tabstospaces    Convert inserted tabs to spaces\n  -T, --tabsize N      Set tab width (1-32)\n\
  -B, --backup         Save original file to filename~ (never overwrite a backup)\n\
  -v, --view           Read-only mode\n  -R, --restricted     Edit only files named at startup\n\
  -S, --softwrap       Display long lines on multiple rows\n\
  -b, --breaklonglines  Hard-wrap long lines while typing\n\
  -r, --fill N         Wrap and justify at N columns (1-4096)\n\
  -m, --mouse          Enable mouse input\n\
  -Y, --syntax NAME    Select syntax highlighting (none disables)\n\
  -!, --magic          Try file-type detection for unmatched syntax\n\
  -G, --locking        Use advisory Mano sidecar locks\n\
  -P, --positionlog    Save and restore cursor positions\n\
  -H, --historylog     Save and restore last search\n\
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
  -L, --nonewlines     Do not add a final newline (current default)\n\
  -Z, --zap            Delete marked regions (current default)\n\
  -s, --speller CMD    External spelling-list command\n\
  --no-cat             Disable the cat background\n  --                   End option processing\n\
  -                    Read UTF-8 text from standard input\n";

#[derive(Debug)]
struct Input { path:PathBuf, pos:Option<(usize,usize)> }
fn parse_pos(s:&str)->Option<(usize,usize)> {
    let s=s.strip_prefix('+')?;
    let (a,b)=s.split_once(',').unwrap_or((s,"1"));
    Some((a.parse::<usize>().ok()?.saturating_sub(1),b.parse::<usize>().ok()?.saturating_sub(1)))
}
fn run(force_restricted:bool)->Result<(),Box<dyn std::error::Error>> {
    let mut args=Vec::new();let mut options=true;
    for arg in env::args().skip(1){
        if arg=="--"{options=false;args.push(arg);continue}
        if options {
            if let Some((name,value))=arg.split_once('='){
                if matches!(name,"--rcfile"|"--tabsize"|"--syntax"|"--fill"|"--speller"){
                    args.push(name.to_owned());args.push(value.to_owned());continue
                }
            }
        }
        args.push(arg);
    }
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
            "-T"|"--tabsize"|"-Y"|"--syntax"|"-r"|"--fill"|"-s"|"--speller"=>{i+=1;}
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
                "-i"|"--autoindent"=>cfg.autoindent=true,
                "-E"|"--tabstospaces"=>cfg.tabs_to_spaces=true,
                "-B"|"--backup"=>cfg.backup=true,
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
                "-F"|"--newbuffer"=>cfg.read_new_buffer=true,
                "-k"|"--cutfromcursor"=>cfg.cut_from_cursor=true,
                "-c"|"--constantshow"=>cfg.constant_show=true,
                "-t"|"--saveonexit"=>cfg.save_on_exit=true,
                "-N"|"--noconvert"=>cfg.no_convert=true,
                "-u"|"--unix"=>cfg.unix_output=true,
                "-w"|"--nowrap"=>cfg.hardwrap=false,
                "-L"|"--nonewlines"|"-Z"|"--zap"=>{},
                "-s"|"--speller"=>{i+=1;cfg.speller=Some(args.get(i).ok_or("Missing speller command")?.clone());},
                "-Y"|"--syntax"=>{i+=1;cfg.syntax_name=Some(args.get(i).ok_or("Missing syntax name")?.clone());},
                "-r"|"--fill"=>{i+=1;cfg.fill=args.get(i).and_then(|s|s.parse::<usize>().ok()).filter(|n|(1..=4096).contains(n)).ok_or("Invalid fill width")?;},
                "-T"|"--tabsize"=>{
                    i+=1;cfg.tabsize=args.get(i).and_then(|s|s.parse::<usize>().ok())
                        .filter(|n|(1..=32).contains(n)).ok_or("Invalid tab size")?;
                }
                _=>{
                    if let Some(p)=parse_pos(arg) {next_pos=Some(p);}
                    else if arg.starts_with('-') && arg!="-" {return Err(format!("Unknown option: {arg}").into())}
                    else {inputs.push(Input{path:storage::expand(arg),pos:next_pos.take()});}
                }
            }
        } else {inputs.push(Input{path:storage::expand(arg),pos:next_pos.take()});}
        i+=1;
    }
    if next_pos.is_some() {return Err("Position requires a filename".into())}
    if restricted {cfg.backup=false;cfg.historylog=false;cfg.positionlog=false;cfg.locking=false;cfg.magic=false;}
    if !cfg.warnings.is_empty() {for warning in cfg.warnings.iter().take(20) {eprintln!("mano: {warning}");}}
    if let Some(name)=&cfg.syntax_name {if name!="none" && !cfg.syntaxes.iter().any(|s|&s.name==name){return Err(format!("Unknown syntax: {name}").into())}}
    let mut buffers=Vec::new();
    let mut stdin_used=false;
    for input in inputs {
        let mut b=if input.path==PathBuf::from("-") {
            if restricted || stdin_used || io::stdin().is_terminal() {
                return Err("Standard input is unavailable or restricted".into());
            }
            stdin_used=true;
            let mut s=String::new();io::stdin().read_to_string(&mut s)?;
            let mut b=buffer::Buffer::default();b.insert(&s);b
        } else {storage::open_with_conversion(&input.path,!cfg.no_convert)?};
        if cfg.unix_output {b.crlf=false;b.cr=false;}
        if cfg.magic {detect_magic(&mut b);}
        if cfg.locking && !cfg.view {if let Some(path)=&b.path {b.lock=Some(storage::lock(path)?);}}
        let pos=input.pos.or_else(||if cfg.positionlog {b.path.as_deref().and_then(state::position)}else{None});
        if let Some((row,col))=pos {b.goto(row,col);}
        buffers.push(b);
    }
    if buffers.is_empty() {
        if restricted {return Err("Restricted mode requires a filename".into())}
        buffers.push(buffer::Buffer::default());
    }
    if !io::stdout().is_terminal() {return Err("An interactive terminal is required".into())}
    ui::run(buffers,cfg,restricted)?;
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
    #[test] fn positions() {assert_eq!(parse_pos("+12,3"),Some((11,2)));assert_eq!(parse_pos("+x"),None);}
}
