// SPDX-License-Identifier: GPL-3.0-or-later
// Mano: experimental Rust implementation of the GNU nano-derived editor.
mod buffer;
mod config;
mod storage;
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
    let args:Vec<String>=env::args().skip(1).collect();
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
            "-T"|"--tabsize"=>{i+=1;}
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
    if restricted {cfg.backup=false;}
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
        } else {storage::open(&input.path)?};
        if let Some((row,col))=input.pos {b.goto(row,col);}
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
pub fn entry(restricted:bool)->ExitCode {
    match run(restricted) {Ok(())=>ExitCode::SUCCESS,Err(e)=>{eprintln!("mano: {e}");ExitCode::FAILURE}}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn positions() {assert_eq!(parse_pos("+12,3"),Some((11,2)));assert_eq!(parse_pos("+x"),None);}
}
