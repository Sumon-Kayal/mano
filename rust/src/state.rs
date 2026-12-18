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
pub fn search()->String{directory().and_then(|dir|read(&dir.join("search")).ok()).unwrap_or_default()}
pub fn save_search(s:&str)->io::Result<()>{
    if let Some(dir)=directory(){write(&dir.join("search"),s)?}Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn position_records_roundtrip_and_replace(){
        let d=tempfile::tempdir().unwrap();let f=d.path().join("positions");
        let a=Path::new("name\twith\nseparator");let b=Path::new("second");
        put_position(&f,a,(2,3)).unwrap();put_position(&f,b,(7,8)).unwrap();
        put_position(&f,a,(4,5)).unwrap();
        assert_eq!(get_position(&f,a),Some((4,5)));assert_eq!(get_position(&f,b),Some((7,8)));
    }
}
