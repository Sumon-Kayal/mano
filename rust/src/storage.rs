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

#[cfg(test)]
pub fn emergency(b:&Buffer)->io::Result<PathBuf> {emergency_scoped(b,None)}
pub fn emergency_scoped(b:&Buffer,root:Option<&Path>)->io::Result<PathBuf> {
    let parent=b.path.as_deref().and_then(Path::parent).unwrap_or(Path::new("."));
    let parent=scoped_path(parent,root)?;
    let mut tmp=tempfile::Builder::new().prefix("mano-recovery-").tempfile_in(parent)
        .or_else(|e|if root.is_none(){tempfile::Builder::new().prefix("mano-recovery-").tempfile()}else{Err(e)})?;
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
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum FileFormat{Unix,Dos,Mac}
impl FileFormat{
    pub fn of(b:&Buffer)->Self{if b.crlf{Self::Dos}else if b.cr{Self::Mac}else{Self::Unix}}
    fn ending(self)->&'static [u8]{match self{Self::Unix=>b"\n",Self::Dos=>b"\r\n",Self::Mac=>b"\r"}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum WriteMode{Overwrite,Append,Prepend}
fn encoded(b:&Buffer)->io::Result<Vec<u8>>{encoded_range(b,0..b.text.len(),FileFormat::of(b))}
fn encoded_range(b:&Buffer,range:std::ops::Range<usize>,format:FileFormat)->io::Result<Vec<u8>>{
    let s:String=b.text.get(range).ok_or_else(||invalid("Invalid export range"))?.iter().collect();
    let s=match format{FileFormat::Dos=>s.replace('\n',"\r\n"),FileFormat::Mac=>s.replace('\n',"\r"),FileFormat::Unix=>s};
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
// Canonical paths enforce the editor's operating-directory policy, including
// existing symlinks and the real parent directory of a new file. This is not
// a process sandbox or an atomic defense against concurrent path replacement.
pub fn scoped_path(path:&Path,root:Option<&Path>)->io::Result<PathBuf>{
    let p=resolved(path)?;
    if root.is_some_and(|r|!p.starts_with(r)){
        return Err(io::Error::new(io::ErrorKind::PermissionDenied,"Outside operating directory"));
    }
    Ok(p)
}
pub fn is_fifo(meta:&fs::Metadata)->bool{
    #[cfg(any(target_os="linux",target_os="android"))]{
        use std::os::unix::fs::FileTypeExt;
        meta.file_type().is_fifo()
    }
    #[cfg(not(any(target_os="linux",target_os="android")))]{let _=meta;false}
}
fn same_identity(a:&fs::Metadata,b:&fs::Metadata)->bool{
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        a.dev()==b.dev() && a.ino()==b.ino() && a.mode()==b.mode()
    }
    #[cfg(not(unix))]{a.file_type()==b.file_type() && a.created().ok()==b.created().ok()}
}
fn unchanged(a:&fs::Metadata,b:&fs::Metadata)->bool{
    if !same_identity(a,b) || a.len()!=b.len() || a.modified().ok()!=b.modified().ok(){return false}
    #[cfg(unix)]{use std::os::unix::fs::MetadataExt;a.ctime()==b.ctime() && a.ctime_nsec()==b.ctime_nsec()}
    #[cfg(not(unix))]{true}
}
pub fn open_unread(path:&Path)->io::Result<Buffer>{
    let p=resolved(path)?;
    let metadata=match fs::metadata(&p){Ok(m)=>Some(m),Err(e) if e.kind()==io::ErrorKind::NotFound=>None,Err(e)=>return Err(e)};
    if metadata.as_ref().is_some_and(|m|!m.is_file()&&!is_fifo(m)){return Err(invalid("Not a regular file or named pipe"))}
    let mut b=Buffer::default();b.path=Some(p);b.unread=metadata;Ok(b)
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
    let (text,format,mixed)=normalize_text(&text,convert,byte_mode);
    let mut b=Buffer::from_text(&text);
    b.path=Some(path); b.disk=disk; b.crlf=format==FileFormat::Dos; b.cr=format==FileFormat::Mac;
    b.byte_mode=byte_mode;b.mixed_endings=mixed;Ok(b)
}
// Nano uses the first LF-containing line break to choose Unix/DOS output;
// preserve the existing pure-Mac extension. Mixed byte-mode files must not
// be normalized: that could silently alter arbitrary non-UTF-8 data.
pub fn normalize_text(s:&str,convert:bool,byte_mode:bool)->(String,FileFormat,bool){
    if !convert{return (s.to_owned(),FileFormat::Unix,false)}
    let mut first=None;let mut dos=false;let mut unix=false;
    for (i,&c) in s.as_bytes().iter().enumerate(){
        if c==b'\n'{
            let format=if i>0&&s.as_bytes()[i-1]==b'\r'{dos=true;FileFormat::Dos}else{unix=true;FileFormat::Unix};
            first.get_or_insert(format);
        }
    }
    if dos&&unix&&byte_mode{return (s.to_owned(),FileFormat::Unix,false)}
    if dos{return (s.replace("\r\n","\n"),first.unwrap_or(FileFormat::Unix),unix)}
    if first.is_none()&&s.contains('\r'){return (s.replace('\r',"\n"),FileFormat::Mac,false)}
    (s.to_owned(),FileFormat::Unix,false)
}
#[cfg(test)]
pub fn save(b:&mut Buffer,path:&Path,backup:bool)->io::Result<()>{save_with_options(b,path,backup,None,None,false)}
pub fn save_with_options(b:&mut Buffer,path:&Path,backup:bool,backupdir:Option<&Path>,root:Option<&Path>,ensure_newline:bool)->io::Result<()> {
    let format=FileFormat::of(b);
    save_with_format(b,path,backup,backupdir,root,ensure_newline,format)
}
pub fn save_with_format(b:&mut Buffer,path:&Path,backup:bool,backupdir:Option<&Path>,root:Option<&Path>,ensure_newline:bool,format:FileFormat)->io::Result<()> {
    let path=scoped_path(path,root)?;
    let same=b.path.as_ref()==Some(&path);
    let unread=if same{b.unread.clone()}else{None};
    if let Some(meta)=unread.as_ref(){
        let now=fs::metadata(&path)?;
        if is_fifo(meta){
            if !same_identity(meta,&now){return Err(invalid("Named pipe changed since opening"))}
            if format!=FileFormat::of(b){return Err(invalid("Cannot change named pipe format"))}
            return save_fifo(b,&path,meta);
        }
        if !unchanged(meta,&now){return Err(invalid("Unread file changed on disk"))}
    }
    let current=match read(&path) {
        Ok(v)=>Some(v),Err(e) if e.kind()==io::ErrorKind::NotFound=>None,Err(e)=>return Err(e)
    };
    if same && unread.is_none() && current!=b.disk { return Err(invalid("File changed on disk; use a different filename to save")); }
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
    // Byte-mode and FIFO data must remain lossless. Text-mode files use
    // Nano's final-newline policy unless --nonewlines has been requested.
    let add_newline=ensure_newline&&!b.byte_mode&&!b.text.is_empty()&&b.text.last()!=Some(&'\n');
    let mut s=encoded_range(b,0..b.text.len(),format)?;
    if add_newline{s.extend_from_slice(format.ending());}
    tmp.write_all(&s)?;
    #[cfg(target_os="linux")]
    if current.is_some(){copy_xattrs(&fs::File::open(&path)?,tmp.as_file())?;}
    tmp.as_file().sync_all()?;
    // Recheck before publishing; this is not a cross-process locking protocol.
    let latest=match read(&path) {
        Ok(v)=>Some(v),Err(e) if e.kind()==io::ErrorKind::NotFound=>None,Err(e)=>return Err(e)
    };
    if latest!=current || unread.as_ref().is_some_and(|m|fs::metadata(&path).map_or(true,|now|!unchanged(m,&now))) { return Err(invalid("File changed during save")); }
    if backup {
        if let Some(ref original)=current {
            let dir=if let Some(dir)=backupdir{scoped_path(dir,root)?}else{parent.clone()};
            let mut old=tempfile::NamedTempFile::new_in(&dir)?;
            old.write_all(original)?;old.as_file().sync_all()?;
            if backupdir.is_some(){
                let basename=path.file_name().ok_or_else(||invalid("Invalid backup filename"))?;
                // Atomic no-clobber publishing makes numbering safe even if
                // two editors back up files with the same basename.
                let mut saved=false;
                for n in 1..=100_000{
                    let mut name=basename.to_os_string();name.push(format!("~.{n}"));
                    match old.persist_noclobber(dir.join(name)){
                        Ok(_)=>{saved=true;break},
                        Err(e) if e.error.kind()==io::ErrorKind::AlreadyExists=>{old=e.file;},
                        Err(e)=>return Err(e.error)
                    }
                }
                if !saved{return Err(invalid("No free backup number"))}
                #[cfg(unix)] fs::File::open(&dir)?.sync_all()?;
            }else{
                let mut name=path.as_os_str().to_os_string();name.push("~");
                old.persist_noclobber(PathBuf::from(name)).map_err(|e|e.error)?;
            }
        }
    }
    if current.is_none() { tmp.persist_noclobber(&path).map_err(|e|e.error)?; }
    else { tmp.persist(&path).map_err(|e|e.error)?; }
    if add_newline{
        let cursor=b.cursor;let mark=b.mark;let end=b.text.len();
        b.replace(end..end,vec!['\n']);b.edit_positions(cursor,mark);
    }
    b.crlf=format==FileFormat::Dos;b.cr=format==FileFormat::Mac;b.mixed_endings=false;
    b.path=Some(path); b.disk=Some(s); b.unread=None; b.saved();
    #[cfg(unix)] fs::File::open(&parent)?.sync_all()?;
    Ok(())
}

// Export without changing the source buffer, cursor, modification state or
// path. Append/prepend preserve the existing destination's bytes exactly;
// the same atomic writer enforces metadata, backup and conflict safeguards.
pub fn export(b:&Buffer,path:&Path,range:std::ops::Range<usize>,mode:WriteMode,format:FileFormat,backup:bool,backupdir:Option<&Path>,root:Option<&Path>,ensure_newline:bool,allow_existing:bool)->io::Result<()>{
    let path=scoped_path(path,root)?;
    if b.path.as_ref()==Some(&path){return Err(invalid("Cannot export into the source file"))}
    let complete=range.start==0&&range.end==b.text.len();
    let mut payload=encoded_range(b,range,format)?;
    if ensure_newline&&complete&&!b.byte_mode&&!b.text.is_empty()&&b.text.last()!=Some(&'\n'){payload.extend_from_slice(format.ending());}
    let mut target=open_with_conversion(&path,false)?;
    if target.disk.is_some()&&(mode==WriteMode::Overwrite||!allow_existing){return Err(invalid("Existing export file was not confirmed"))}
    let original=target.disk.as_deref().unwrap_or(&[]);
    let bytes=match mode{WriteMode::Overwrite=>payload,WriteMode::Append=>[original,payload.as_slice()].concat(),WriteMode::Prepend=>[payload.as_slice(),original].concat()};
    target.text=bytes.iter().copied().map(char::from).collect();
    target.byte_mode=true;target.crlf=false;target.cr=false;
    save_with_options(&mut target,&path,backup,backupdir,root,false)
}

// Pipes are output streams, not regular files. Do not read, rename, back up,
// or recover them to disk. Nonblocking open avoids hanging without a reader.
#[cfg(any(target_os="linux",target_os="android"))]
fn save_fifo(b:&mut Buffer,path:&Path,meta:&fs::Metadata)->io::Result<()>{
    use std::{os::unix::{fs::OpenOptionsExt,io::AsRawFd},time::{Duration,Instant}};
    let mut stream=fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK|libc::O_NOFOLLOW).open(path)?;
    let actual=stream.metadata()?;
    if !is_fifo(&actual)||!same_identity(meta,&actual){return Err(invalid("Named pipe changed during open"))}
    let bytes=encoded(b)?;let start=Instant::now();let mut sent=0;
    while sent<bytes.len(){
        match stream.write(&bytes[sent..]){
            Ok(0)=>return Err(io::Error::new(io::ErrorKind::WriteZero,format!("Pipe stopped after {sent} bytes"))),
            Ok(n)=>sent+=n,
            Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::Interrupted)=>{
                if start.elapsed()>=Duration::from_secs(5){return Err(io::Error::new(io::ErrorKind::TimedOut,format!("Pipe timed out after {sent} bytes")))}
                let mut fd=libc::pollfd{fd:stream.as_raw_fd(),events:libc::POLLOUT,revents:0};
                // SAFETY: fd is live and the pointer refers to one pollfd.
                let rc=unsafe{libc::poll(&mut fd,1,100)};
                if rc<0&&io::Error::last_os_error().kind()!=io::ErrorKind::Interrupted{return Err(io::Error::last_os_error())}
            }
            Err(e)=>return Err(io::Error::new(e.kind(),format!("Pipe write failed after {sent} bytes: {e}")))
        }
    }
    b.saved();Ok(())
}
#[cfg(not(any(target_os="linux",target_os="android")))]
fn save_fifo(_: &mut Buffer,_:&Path,_:&fs::Metadata)->io::Result<()>{Err(invalid("Named pipes unsupported on this platform"))}

#[cfg(test)]
fn open(path:&Path)->io::Result<Buffer>{open_with_conversion(path,true)}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn mixed_line_endings_follow_first_format_without_corrupting_bytes(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("mixed");
        fs::write(&p,b"a\r\nb\nc\r\n").unwrap();let mut b=open(&p).unwrap();
        assert!(b.crlf&&b.mixed_endings);assert_eq!(b.string(),"a\nb\nc\n");
        save(&mut b,&p,false).unwrap();assert_eq!(fs::read(&p).unwrap(),b"a\r\nb\r\nc\r\n");assert!(!b.mixed_endings);
        fs::write(&p,b"a\nb\r\n").unwrap();let mut b=open(&p).unwrap();
        assert!(!b.crlf&&b.mixed_endings);save(&mut b,&p,false).unwrap();assert_eq!(fs::read(&p).unwrap(),b"a\nb\n");
        fs::write(&p,b"\xff\r\nb\n").unwrap();let mut b=open(&p).unwrap();
        assert!(b.byte_mode);save(&mut b,&p,false).unwrap();assert_eq!(fs::read(&p).unwrap(),b"\xff\r\nb\n");
        fs::write(&p,b"a\r\nb\n").unwrap();let mut b=open_with_conversion(&p,false).unwrap();save(&mut b,&p,false).unwrap();assert_eq!(fs::read(&p).unwrap(),b"a\r\nb\n");
    }
    #[test] fn export_and_format_keep_source_and_target_safe(){
        let d=tempfile::tempdir().unwrap();let source=d.path().join("source");let output=d.path().join("output");
        fs::write(&source,b"abc\ndef").unwrap();let b=open(&source).unwrap();
        fs::write(&output,[0xff,0x0a]).unwrap();
        export(&b,&output,0..3,WriteMode::Append,FileFormat::Unix,false,None,None,false,true).unwrap();
        assert_eq!(fs::read(&output).unwrap(),b"\xff\nabc");
        export(&b,&output,4..7,WriteMode::Prepend,FileFormat::Mac,false,None,None,false,true).unwrap();
        assert_eq!(fs::read(&output).unwrap(),b"def\xff\nabc");
        assert!(export(&b,&output,0..3,WriteMode::Append,FileFormat::Unix,false,None,None,false,false).is_err());
        assert!(export(&b,&source,0..3,WriteMode::Append,FileFormat::Unix,false,None,None,false,true).is_err());
        assert!(export(&b,&output,0..3,WriteMode::Overwrite,FileFormat::Unix,false,None,None,false,true).is_err());
        assert_eq!(b.string(),"abc\ndef");assert!(!b.dirty());
        let mut b=b;save_with_format(&mut b,&source,false,None,None,true,FileFormat::Dos).unwrap();
        assert_eq!(fs::read(&source).unwrap(),b"abc\r\ndef\r\n");
        assert!(b.crlf&&!b.cr);
    }
    #[test] fn final_newline_policy_preserves_encoding_and_failed_buffers(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("file");
        fs::write(&p,b"a\r\nb").unwrap();let mut b=open(&p).unwrap();
        save_with_options(&mut b,&p,false,None,None,true).unwrap();
        assert_eq!(fs::read(&p).unwrap(),b"a\r\nb\r\n");
        assert_eq!(b.string(),"a\nb\n");assert!(!b.dirty());
        save_with_options(&mut b,&p,false,None,None,true).unwrap();
        assert_eq!(fs::read(&p).unwrap(),b"a\r\nb\r\n");
        b.move_to(b.text.len());b.insert("c");fs::write(&p,b"outside").unwrap();
        assert!(save_with_options(&mut b,&p,false,None,None,true).is_err());
        assert_eq!(b.string(),"a\nb\nc");
        fs::write(&p,[0xff,0x61]).unwrap();let mut raw=open(&p).unwrap();
        save_with_options(&mut raw,&p,false,None,None,true).unwrap();
        assert_eq!(fs::read(&p).unwrap(),[0xff,0x61]);
    }
    #[test] fn versioned_backups_and_unread_conflict(){
        let d=tempfile::tempdir().unwrap();let p=d.path().join("file");let backups=d.path().join("backups");fs::create_dir(&backups).unwrap();
        fs::write(&p,"original").unwrap();let mut b=open_unread(&p).unwrap();assert!(b.text.is_empty() && b.disk.is_none() && b.unread.is_some());
        b.insert("first");save_with_options(&mut b,&p,true,Some(&backups),Some(d.path()),false).unwrap();assert_eq!(fs::read_to_string(backups.join("file~.1")).unwrap(),"original");
        b.insert(" second");save_with_options(&mut b,&p,true,Some(&backups),Some(d.path()),false).unwrap();assert_eq!(fs::read_to_string(backups.join("file~.2")).unwrap(),"first");
        let mut unread=open_unread(&p).unwrap();unread.insert("overwrite");fs::write(&p,"outside change").unwrap();
        assert!(save(&mut unread,&p,false).is_err());assert_eq!(fs::read_to_string(&p).unwrap(),"outside change");
    }
    #[test] fn operating_directory_rejects_escapes(){
        let d=tempfile::tempdir().unwrap();let root=d.path().join("root");fs::create_dir(&root).unwrap();let outside=d.path().join("outside");fs::write(&outside,"protected").unwrap();
        assert!(scoped_path(&outside,Some(&root)).is_err());assert!(scoped_path(&root.join("../outside"),Some(&root)).is_err());
        assert!(scoped_path(&root.join("new"),Some(&root)).is_ok());
        #[cfg(unix)]{std::os::unix::fs::symlink(&outside,root.join("link")).unwrap();assert!(scoped_path(&root.join("link"),Some(&root)).is_err());}
    }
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
