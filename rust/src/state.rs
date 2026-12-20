// SPDX-License-Identifier: GPL-3.0-or-later
use std::{env,fs,io::{self,Read,Write},path::{Path,PathBuf}};

fn directory()->Option<PathBuf> {
    env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        .or_else(||env::var_os("HOME").map(|p|PathBuf::from(p).join(".local/state")))
        .map(|p|p.join("mano"))
}
fn read(path:&Path)->io::Result<String>{
    let mut buf=String::new();
    fs::File::open(path)?.take(1024*1024).read_to_string(&mut buf)?;
    Ok(buf)
}
fn write(path:&Path,s:&str)->io::Result<()> {
    let dir=path.parent().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"Missing state directory"))?;
    let mut builder=fs::DirBuilder::new();builder.recursive(true);
    #[cfg(unix)] {use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
    builder.create(dir)?;
    let mut tmp=tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(s.as_bytes())?;tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e|e.error)?;
    Ok(())
}
fn encode(s:&str)->String {s.bytes().map(|b|format!("{b:02x}")).collect()}
fn get_position(file:&Path,path:&Path)->Option<(usize,usize)>{
    let key=encode(path.to_str()?);
    let text=read(file).ok()?;
    for line in text.lines() {
        let mut parts=line.split('\t');
        if parts.next()==Some(key.as_str()){
            return Some((parts.next()?.parse().ok()?,parts.next()?.parse().ok()?))
        }
    }
    None
}
fn put_position(file:&Path,path:&Path,pos:(usize,usize))->io::Result<()>{
    let Some(path)=path.to_str() else{return Ok(())};
    let key=encode(path);
    let existing=read(file).unwrap_or_default();
    let mut lines=existing.lines().filter(|l|l.split('\t').next()!=Some(key.as_str()))
        .take(999).map(str::to_owned).collect::<Vec<_>>();
    lines.insert(0,format!("{key}\t{}\t{}",pos.0,pos.1));
    write(file,&lines.join("\n"))
}
pub fn position(path:&Path)->Option<(usize,usize)>{get_position(&directory()?.join("positions"),path)}
pub fn save_position(path:&Path,pos:(usize,usize))->io::Result<()>{
    if let Some(dir)=directory(){put_position(&dir.join("positions"),path,pos)?}Ok(())
}
const HISTORY_LIMIT:usize=100;
fn decode(s:&str)->Option<String>{
    if s.len()%2!=0 || !s.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    let bytes=(0..s.len()).step_by(2).map(|i|u8::from_str_radix(&s[i..i+2],16)).collect::<Result<Vec<_>,_>>().ok()?;
    String::from_utf8(bytes).ok()
}
pub fn remember(history:&mut Vec<String>,value:&str){
    if value.len()>4096{return}
    history.retain(|v|v!=value);history.insert(0,value.into());history.truncate(HISTORY_LIMIT);
}
fn read_history(file:&Path)->Vec<String>{
    read(file).unwrap_or_default().lines().filter_map(|s|decode(s.strip_prefix('x')?)).take(HISTORY_LIMIT).collect()
}
fn write_history(file:&Path,history:&[String])->io::Result<()>{
    let mut entries=read_history(file);
    for value in history.iter().rev(){remember(&mut entries,value);}
    let data=entries.iter().map(|v|format!("x{}",encode(v))).collect::<Vec<_>>().join("\n");
    write(file,&data)
}
pub fn history(replace:bool)->Vec<String>{
    let Some(dir)=directory()else{return Vec::new()};
    let mut entries=read_history(&dir.join(if replace{"replacement-history"}else{"search-history"}));
    if entries.is_empty() && !replace {
        if let Ok(s)=read(&dir.join("search")){if !s.is_empty(){remember(&mut entries,&s)}}
    }
    entries
}
pub fn save_history(replace:bool,history:&[String])->io::Result<()>{
    if let Some(dir)=directory(){write_history(&dir.join(if replace{"replacement-history"}else{"search-history"}),history)?}Ok(())
}
pub fn commands()->Vec<String>{
    directory().map(|d|read_history(&d.join("command-history"))).unwrap_or_default()
}
pub fn save_commands(history:&[String])->io::Result<()>{
    if let Some(dir)=directory(){write_history(&dir.join("command-history"),history)?}Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn history_roundtrip_recent_first(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("history");
        let mut h=Vec::new();remember(&mut h,"one\nline");remember(&mut h,"two\tline");remember(&mut h,"one\nline");
        write_history(&p,&h).unwrap();assert_eq!(read_history(&p),vec!["one\nline","two\tline"]);
    }
    #[test] fn position_records_roundtrip_and_replace(){
        let d=tempfile::tempdir().unwrap();let f=d.path().join("positions");
        let a=Path::new("name\twith\nseparator");let b=Path::new("second");
        put_position(&f,a,(2,3)).unwrap();put_position(&f,b,(7,8)).unwrap();
        put_position(&f,a,(4,5)).unwrap();
        assert_eq!(get_position(&f,a),Some((4,5)));assert_eq!(get_position(&f,b),Some((7,8)));
    }
}
