// SPDX-License-Identifier: GPL-3.0-or-later
// Explicitly invoked tools only. Never interpret a command through a shell
// and never give a tool the original file to modify.
use std::{io::{self,Read,Write,Seek,SeekFrom},path::Path,process::{Command,Stdio},thread,time::{Duration,Instant}};

const MAX_OUTPUT:u64=4*1024*1024;
pub struct Output {pub stdout:String,pub stderr:String,pub success:bool,pub snapshot:Option<String>,pub snapshot_path:std::path::PathBuf}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Diagnostic{pub row:usize,pub col:usize,pub message:String}

fn text(file:&mut std::fs::File)->io::Result<String>{
    file.seek(SeekFrom::Start(0))?;
    let mut bytes=Vec::new();file.take(MAX_OUTPUT+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>MAX_OUTPUT{return Err(io::Error::new(io::ErrorKind::InvalidData,"Tool output exceeds 4 MiB"))}
    String::from_utf8(bytes).map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))
}

// Commands use a deliberately limited argv syntax: whitespace separates
// arguments, double quotes group spaces, a backslash escapes the next char.
pub fn argv(command:&str)->io::Result<Vec<String>> {
    let mut args=Vec::new();let mut token=String::new();let mut quoted=false;let mut started=false;
    let mut chars=command.chars();
    while let Some(c)=chars.next(){
        match c {
            '\\'=>{token.push(chars.next().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"Trailing escape"))?);started=true;}
            '"'=>{quoted=!quoted;started=true;}
            c if c.is_whitespace()&&!quoted=>if started{args.push(std::mem::take(&mut token));started=false;},
            c=>{token.push(c);started=true;}
        }
    }
    if quoted{return Err(io::Error::new(io::ErrorKind::InvalidInput,"Unclosed quote"))}
    if started{args.push(token)}
    if args.first().is_none_or(String::is_empty){return Err(io::Error::new(io::ErrorKind::InvalidInput,"No command"))}
    Ok(args)
}

pub fn run(command:&str,input:&str,path:Option<&Path>,append_snapshot:bool)->io::Result<Output>{
    run_bytes(command,input.as_bytes(),path,append_snapshot)
}
pub fn run_bytes(command:&str,input:&[u8],path:Option<&Path>,append_snapshot:bool)->io::Result<Output>{
    let args=argv(command)?;
    let suffix=path.and_then(Path::extension).and_then(|x|x.to_str()).map(|s|format!(".{s}")).unwrap_or_default();
    let mut snapshot=tempfile::Builder::new().prefix("mano-tool-").suffix(&suffix).tempfile()?;
    snapshot.write_all(input)?;snapshot.flush()?;
    let mut stdin=snapshot.reopen()?;stdin.seek(SeekFrom::Start(0))?;
    let mut stdout=tempfile::tempfile()?;let mut stderr=tempfile::tempfile()?;
    let mut cmd=Command::new(&args[0]);cmd.args(&args[1..]);
    if append_snapshot{cmd.arg(snapshot.path());}
    cmd.stdin(Stdio::from(stdin)).stdout(Stdio::from(stdout.try_clone()?)).stderr(Stdio::from(stderr.try_clone()?));
    let mut child=cmd.spawn()?;
    let until=Instant::now()+Duration::from_secs(15);
    let status=loop{
        if let Some(status)=child.try_wait()?{break status}
        if stdout.metadata()?.len()>MAX_OUTPUT || stderr.metadata()?.len()>MAX_OUTPUT {
            let _=child.kill();let _=child.wait();
            return Err(io::Error::new(io::ErrorKind::InvalidData,"Tool output exceeds 4 MiB"));
        }
        if Instant::now()>=until{
            let _=child.kill();let _=child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut,"Tool exceeded 15 seconds"));
        }
        thread::sleep(Duration::from_millis(25));
    };
    let path=snapshot.path().to_path_buf();
    let snapshot_text=if append_snapshot && std::fs::symlink_metadata(&path).is_ok_and(|m|m.is_file()){
        std::fs::File::open(&path).and_then(|mut f|text(&mut f)).ok()
    }else{None};
    Ok(Output{stdout:text(&mut stdout)?,stderr:text(&mut stderr)?,success:status.success(),snapshot:snapshot_text,snapshot_path:path})
}

pub fn diagnostics(output:&str,path:&Path)->Vec<Diagnostic>{
    let re=regex::Regex::new(r"(?m)^([^:\n]+):([0-9]+)(?::([0-9]+))?:[ \t]*(.*)$").expect("diagnostic regex");
    re.captures_iter(output).filter_map(|c|{
        let file=Path::new(c.get(1)?.as_str());
        if file!=path && file.file_name()!=path.file_name(){return None}
        let row=c.get(2)?.as_str().parse::<usize>().ok()?.saturating_sub(1);
        let col=c.get(3).and_then(|m|m.as_str().parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
        Some(Diagnostic{row,col,message:c.get(4)?.as_str().to_owned()})
    }).collect()
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn command_arguments_are_not_shell_expansions(){
        assert_eq!(argv("echo \"hello world\" $HOME ;").unwrap(),vec!["echo","hello world","$HOME",";"]);
        assert!(argv("echo \"bad").is_err());
    }
    #[test] fn diagnostic_locations(){
        let p=Path::new("/tmp/mano-test.rs");
        let d=diagnostics("/tmp/mano-test.rs:3:7: bad\nother.rs:2:9: skip\n/tmp/mano-test.rs:10: warning",p);
        assert_eq!(d,vec![Diagnostic{row:2,col:6,message:"bad".into()},Diagnostic{row:9,col:0,message:"warning".into()}]);
    }
    #[cfg(unix)]
    #[test] fn snapshot_formatter(){
        let r=run("sed -i s/lower/UPPER/","lower\n",Some(Path::new("a.txt")),true).unwrap();
        assert!(r.success);assert_eq!(r.snapshot.as_deref(),Some("UPPER\n"));
    }
    #[cfg(unix)]
    #[test] fn actual_process_roundtrip(){
        let result=run("tr a-z A-Z","hello\n",Some(Path::new("text.txt")),false).unwrap();
        assert!(result.success);assert_eq!(result.stdout,"HELLO\n");
    }
}
