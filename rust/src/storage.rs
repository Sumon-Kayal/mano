// SPDX-License-Identifier: GPL-3.0-or-later
use crate::buffer::Buffer;
use std::{fs, io::{self, Write}, path::{Path, PathBuf}};

// A separate, stable sidecar inode keeps the advisory lock valid across an
// atomic replacement of the edited file. Do not unlink it while another
// process could already be waiting on that inode.
#[derive(Debug)]
pub struct FileLock { _file: fs::File }
pub fn lock(path:&Path)->io::Result<FileLock> {
    use fs2::FileExt;
    let mut name=path.as_os_str().to_os_string();name.push(".mano.lock");
    let mut options=fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let name=PathBuf::from(name);
    if let Ok(meta)=fs::symlink_metadata(&name){if !meta.is_file(){return Err(invalid("Not a regular lock file"))}}
    let file=options.open(name)?;
    if !file.metadata()?.is_file(){return Err(invalid("Not a regular lock file"))}
    FileExt::try_lock_exclusive(&file)?;
    Ok(FileLock{_file:file})
}

pub fn emergency(b:&Buffer)->io::Result<PathBuf> {
    let parent=b.path.as_deref().and_then(Path::parent).unwrap_or(Path::new("."));
    let mut tmp=tempfile::Builder::new().prefix("mano-recovery-").tempfile_in(parent)
        .or_else(|_|tempfile::Builder::new().prefix("mano-recovery-").tempfile())?;
    let s=encoded(b)?;
    tmp.write_all(&s)?;tmp.as_file().sync_all()?;
    let (_,path)=tmp.keep().map_err(|e|e.error)?;
    Ok(path)
}

#[cfg(target_os="linux")]
fn copy_xattrs(from:&fs::File,to:&fs::File)->io::Result<()> {
    use xattr::FileExt;
    for name in from.list_xattr()? {
        if name=="security.capability" {return Err(invalid("Refusing to replace a file with Linux capabilities"))}
        let value=from.get_xattr(&name)?.ok_or_else(||invalid("File attributes changed during save"))?;
        to.set_xattr(&name,&value)?;
    }
    Ok(())
}
fn encoded(b:&Buffer)->io::Result<Vec<u8>>{
    let s=b.string();
    let s=if b.crlf{s.replace('\n',"\r\n")}else if b.cr{s.replace('\n',"\r")}else{s};
    if b.byte_mode{
        s.chars().map(|c|u8::try_from(c as u32).map_err(|_|invalid("Byte-mode file contains a character outside U+0000..U+00FF; save cancelled"))).collect()
    }else{Ok(s.into_bytes())}
}
fn invalid(msg: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput,msg) }

pub fn expand(path: &str) -> PathBuf {
    if let Some(tail)=path.strip_prefix("~/") {
        if let Some(home)=std::env::var_os("HOME") { return PathBuf::from(home).join(tail); }
    }
    PathBuf::from(path)
}

// Resolve existing links before editing; never replace a symlink itself.
pub fn resolved(path:&Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(p)=>Ok(p),
        Err(e) if e.kind()==io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() { return Err(e); }
            let parent=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let name=path.file_name().ok_or_else(||invalid("Invalid filename"))?;
            Ok(fs::canonicalize(parent)?.join(name))
        }
        Err(e)=>Err(e),
    }
}
pub fn read(path:&Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() { return Err(invalid("Not a regular file")); }
    fs::read(path)
}
pub fn open_with_conversion(path:&Path,convert:bool) -> io::Result<Buffer> {
    let path=resolved(path)?;
    let disk=match read(&path) {
        Ok(v)=>Some(v), Err(e) if e.kind()==io::ErrorKind::NotFound=>None, Err(e)=>return Err(e)
    };
    let bytes=disk.as_deref().unwrap_or(&[]);
    let (text,byte_mode)=match std::str::from_utf8(bytes){
        Ok(s)=>(s.to_owned(),false),
        Err(_)=>(bytes.iter().map(|&b|char::from(b)).collect::<String>(),true),
    };
    let s=text.as_str();
    let crlf=convert && s.contains("\r\n") && s.as_bytes().iter().enumerate()
        .all(|(i,&c)| c!=b'\n' || (i>0 && s.as_bytes()[i-1]==b'\r'));
    let cr=convert && s.contains('\r') && !s.contains('\n');
    let mut b=Buffer::from_text(&if crlf { s.replace("\r\n","\n") } else if cr{s.replace('\r',"\n")}else { s.to_owned() });
    b.path=Some(path); b.disk=disk; b.crlf=crlf; b.cr=cr; b.byte_mode=byte_mode; Ok(b)
}
pub fn save(b:&mut Buffer, path:&Path, backup:bool) -> io::Result<()> {
    let path=resolved(path)?;
    let same=b.path.as_ref()==Some(&path);
    let current=match read(&path) {
        Ok(v)=>Some(v),Err(e) if e.kind()==io::ErrorKind::NotFound=>None,Err(e)=>return Err(e)
    };
    if same && current!=b.disk { return Err(invalid("File changed on disk; use a different filename to save")); }
    if !same && current.is_some() { return Err(invalid("Save-as would overwrite another file")); }
    let parent=path.parent().ok_or_else(||invalid("Invalid parent directory"))?.to_path_buf();
    let mut tmp=tempfile::NamedTempFile::new_in(&parent)?;
    if current.is_some() {
        let metadata=fs::metadata(&path)?;
        if metadata.permissions().readonly() { return Err(invalid("File is read-only")); }
        #[cfg(unix)] {
            use std::os::unix::fs::MetadataExt;
            if metadata.nlink()>1 { return Err(invalid("Refusing to replace a multiply linked file")); }
            // Preserve owner/group where possible; refuse changes rather than silently losing them.
            let tm=tmp.as_file().metadata()?;
            if metadata.uid()!=tm.uid() || metadata.gid()!=tm.gid() {
                return Err(invalid("Atomic save would change file ownership"));
            }
        }
        tmp.as_file().set_permissions(metadata.permissions())?;
    }
    let s=encoded(b)?;
    tmp.write_all(&s)?;
    #[cfg(target_os="linux")]
    if current.is_some(){copy_xattrs(&fs::File::open(&path)?,tmp.as_file())?;}
    tmp.as_file().sync_all()?;
    // Recheck before publishing; this is not a cross-process locking protocol.
    let latest=match read(&path) {
        Ok(v)=>Some(v),Err(e) if e.kind()==io::ErrorKind::NotFound=>None,Err(e)=>return Err(e)
    };
    if latest!=current { return Err(invalid("File changed during save")); }
    if backup {
        if let Some(ref original)=current {
            let mut name=path.as_os_str().to_os_string(); name.push("~");
            let mut old=tempfile::NamedTempFile::new_in(&parent)?;
            old.write_all(original)?; old.as_file().sync_all()?;
            old.persist_noclobber(PathBuf::from(name)).map_err(|e|e.error)?;
        }
    }
    if current.is_none() { tmp.persist_noclobber(&path).map_err(|e|e.error)?; }
    else { tmp.persist(&path).map_err(|e|e.error)?; }
    b.path=Some(path); b.disk=Some(s); b.saved();
    #[cfg(unix)] fs::File::open(&parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
fn open(path:&Path)->io::Result<Buffer>{open_with_conversion(path,true)}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn crlf_roundtrip_and_conflict() {
        let d=tempfile::tempdir().unwrap(); let p=d.path().join("x");
        fs::write(&p,b"a\r\nb\r\n").unwrap();
        let mut b=open(&p).unwrap(); b.move_to(1); b.insert("!");
        save(&mut b,&p,false).unwrap(); assert_eq!(fs::read(&p).unwrap(),b"a!\r\nb\r\n");
        fs::write(&p,"external").unwrap(); b.insert("x");
        assert!(save(&mut b,&p,false).is_err()); assert!(b.dirty());
        assert_eq!(fs::read(&p).unwrap(),b"external");
    }
    #[test] fn save_new_and_reject_overwrite() {
        let d=tempfile::tempdir().unwrap(); let p=d.path().join("x");
        let mut b=Buffer::from_text("new");
        save(&mut b,&p,false).unwrap(); assert!(!b.dirty());
        let mut other=Buffer::from_text("bad");
        assert!(save(&mut other,&p,false).is_err());
        assert_eq!(fs::read(&p).unwrap(),b"new");
    }
    #[cfg(target_os="linux")]
    #[test] fn preserve_linux_extended_attributes(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("x");
        fs::write(&p,"before").unwrap();xattr::set(&p,"user.mano-test",b"metadata").unwrap();
        let mut b=open(&p).unwrap();b.insert("after");
        save(&mut b,&p,false).unwrap();
        assert_eq!(xattr::get(&p,"user.mano-test").unwrap().unwrap(),b"metadata");
    }
    #[test] fn classic_mac_roundtrip(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("mac.txt");
        fs::write(&p,b"first\rsecond\r").unwrap();
        let mut b=open(&p).unwrap();assert!(b.cr);assert_eq!(b.string(),"first\nsecond\n");
        b.goto(1,6);b.insert("!");save(&mut b,&p,false).unwrap();
        assert_eq!(fs::read(&p).unwrap(),b"first\rsecond!\r");
    }
    #[test] fn locking_and_emergency() {
        let d=tempfile::tempdir().unwrap();let p=d.path().join("x");
        let first=lock(&p).unwrap();assert!(lock(&p).is_err());drop(first);
        assert!(lock(&p).is_ok());
        fs::write(&p,"original").unwrap();
        let mut b=open(&p).unwrap();b.insert("new");
        let recovery=emergency(&b).unwrap();
        assert_eq!(fs::read_to_string(recovery).unwrap(),"neworiginal");
        assert_eq!(fs::read_to_string(p).unwrap(),"original");
    }
    #[test] fn lossless_byte_mode_and_directory_rejection(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("x");
        fs::write(&p,[0xff,0x80,b'a',0]).unwrap();
        let mut b=open(&p).unwrap();assert!(b.byte_mode);
        b.move_to(3);b.insert("!");
        save(&mut b,&p,false).unwrap();assert_eq!(fs::read(&p).unwrap(),[0xff,0x80,b'a',b'!',0]);
        b.insert("猫");assert!(save(&mut b,&p,false).is_err());
        assert_eq!(fs::read(&p).unwrap(),[0xff,0x80,b'a',b'!',0]);
        assert!(open(d.path()).is_err());
    }
}
