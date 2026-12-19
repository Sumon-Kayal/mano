// SPDX-License-Identifier: GPL-3.0-or-later
//! POSIX ERE adapter for the supported Linux/Android targets. The editor is
//! Rust; this module uses the platform libc's POSIX regex and locale APIs.
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Match {
    pub groups: [Option<Range<usize>>; 10],
}
impl Match {
    pub fn range(&self)->Range<usize>{self.groups[0].clone().expect("whole match")}
    pub fn expand(&self, text:&str, replacement:&str)->String{
        let mut result=String::new();let mut chars=replacement.chars().peekable();
        while let Some(c)=chars.next(){
            if c=='\\'{
                match chars.peek().copied(){
                    Some(n @ '1'..='9')=>{
                        chars.next();
                        if let Some(r)=&self.groups[n as usize-'0' as usize]{result.push_str(&text[r.clone()]);}
                    }
                    Some('\\')=>{chars.next();result.push('\\');}
                    _=>result.push('\\'),
                }
            }else{result.push(c)}
        }
        result
    }
}
pub struct Subject<'a>{
    pub text:&'a str,
    #[cfg(any(target_os="linux",target_os="android"))]
    bytes:Vec<u8>,
}
impl<'a> Subject<'a>{
    pub fn new(text:&'a str)->Self{
        #[cfg(any(target_os="linux",target_os="android"))]
        let bytes={let mut b=text.as_bytes().to_vec();b.push(0);b};
        Self{text,#[cfg(any(target_os="linux",target_os="android"))]bytes}
    }
    pub fn advance(&self,at:usize)->Option<usize>{
        if at>=self.text.len(){None}else{Some(at+self.text[at..].chars().next()?.len_utf8())}
    }
}
#[cfg(any(target_os="linux",target_os="android"))]
mod native{
    use super::*;
    use std::{ffi::{CStr,CString},mem::MaybeUninit,ptr,rc::Rc};

    struct Locale(libc::locale_t);
    impl Locale {
        fn new()->Result<Self,String>{
            // SAFETY: names are valid C strings; null base requests a new locale.
            let loc=unsafe{libc::newlocale(libc::LC_ALL_MASK,c"C.UTF-8".as_ptr(),ptr::null_mut())};
            if loc.is_null(){return Err("UTF-8 POSIX locale unavailable".into())}
            Ok(Self(loc))
        }
        fn enter(&self)->Result<LocaleGuard,String>{
            // SAFETY: locale is owned by self, and the guard restores the
            // calling thread's previous locale before self is dropped.
            let old=unsafe{libc::uselocale(self.0)};
            if old.is_null(){return Err("Cannot select POSIX locale".into())}
            Ok(LocaleGuard(old))
        }
    }
    struct LocaleGuard(libc::locale_t);
    impl Drop for LocaleGuard{
        fn drop(&mut self){unsafe{libc::uselocale(self.0);}}
    }
    impl Drop for Locale{
        fn drop(&mut self){unsafe{libc::freelocale(self.0);}}
    }
    struct Compiled{regex:Box<libc::regex_t>,locale:Locale}
    impl Drop for Compiled{
        fn drop(&mut self){
            let _guard=self.locale.enter().ok();
            // SAFETY: successful regcomp initialized this object exactly once.
            unsafe{libc::regfree(self.regex.as_mut());}
        }
    }
    #[derive(Clone)]
    pub struct Pattern(Rc<Compiled>);
    impl std::fmt::Debug for Pattern{
        fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("POSIX ERE")}
    }
    fn error(code:libc::c_int,regex:*const libc::regex_t)->String{
        let mut bytes=[0i8;512];
        // SAFETY: regerror accepts regex from regcomp, including failure; the
        // supplied writable buffer is 512 bytes and libc NUL-terminates it.
        unsafe{libc::regerror(code,regex,bytes.as_mut_ptr().cast(),bytes.len());}
        unsafe{CStr::from_ptr(bytes.as_ptr().cast())}.to_string_lossy().into_owned()
    }
    impl Pattern{
        pub fn new(pattern:&str,insensitive:bool)->Result<Self,String>{
            let p=CString::new(pattern).map_err(|_|"NUL in regular expression".to_string())?;
            let locale=Locale::new()?;
            let regex={
                let _guard=locale.enter()?;
                let mut regex=Box::new(MaybeUninit::<libc::regex_t>::zeroed());
                let flags=libc::REG_EXTENDED|libc::REG_NEWLINE|if insensitive{libc::REG_ICASE}else{0};
                // SAFETY: pointer is suitably aligned writable regex_t storage,
                // pattern is NUL-terminated, and flags are POSIX regcomp flags.
                let rc=unsafe{libc::regcomp(regex.as_mut_ptr(),p.as_ptr(),flags)};
                if rc!=0{return Err(error(rc,regex.as_ptr()))}
                // SAFETY: regcomp returned success. The allocation stays fixed.
                unsafe{regex.assume_init()}
            };
            Ok(Self(Rc::new(Compiled{regex,locale})))
        }
        pub fn find_at(&self,subject:&Subject<'_>,start:usize)->Result<Option<Match>,String>{
            if start>subject.text.len() || !subject.text.is_char_boundary(start){return Err("Invalid regex start".into())}
            let _guard=self.0.locale.enter()?;
            let mut offsets:[libc::regmatch_t;10]=std::array::from_fn(|_|libc::regmatch_t{rm_so:-1,rm_eo:-1});
            offsets[0].rm_so=start.try_into().map_err(|_|"Regex input offset too large")?;
            offsets[0].rm_eo=subject.text.len().try_into().map_err(|_|"Regex input too large")?;
            let not_bol=if start>0 && subject.bytes[start-1]!=b'\n'{libc::REG_NOTBOL}else{0};
            // SAFETY: compiled regex is live, the subject has a trailing NUL
            // and REG_STARTEND bounds the readable region; offsets has 10 slots.
            let rc=unsafe{libc::regexec(self.0.regex.as_ref(),subject.bytes.as_ptr().cast(),offsets.len(),offsets.as_mut_ptr(),libc::REG_STARTEND|not_bol)};
            if rc==libc::REG_NOMATCH{return Ok(None)}
            if rc!=0{return Err(error(rc,self.0.regex.as_ref()))}
            let mut groups=std::array::from_fn(|_|None);
            for (i,m) in offsets.iter().enumerate(){
                if m.rm_so<0 || m.rm_eo<0{continue}
                let a=m.rm_so as usize;let b=m.rm_eo as usize;
                if a>b || b>subject.text.len() || !subject.text.is_char_boundary(a) || !subject.text.is_char_boundary(b){
                    return Err("POSIX regex returned non-character offsets".into())
                }
                groups[i]=Some(a..b);
            }
            if groups[0].is_none(){return Err("Missing POSIX whole match".into())}
            Ok(Some(Match{groups}))
        }
    }
}
#[cfg(any(target_os="linux",target_os="android"))]
pub use native::Pattern;

#[cfg(not(any(target_os="linux",target_os="android")))]
#[derive(Clone,Debug)]
pub struct Pattern(regex::Regex);
#[cfg(not(any(target_os="linux",target_os="android")))]
impl Pattern{
    pub fn new(p:&str,insensitive:bool)->Result<Self,String>{
        regex::RegexBuilder::new(&p.replace(r"\<",r"\b").replace(r"\>",r"\b"))
            .case_insensitive(insensitive).multi_line(true).build().map(Self).map_err(|e|e.to_string())
    }
    pub fn find_at(&self,s:&Subject<'_>,start:usize)->Result<Option<Match>,String>{
        Ok(self.0.captures_at(s.text,start).map(|c|Match{groups:std::array::from_fn(|i|c.get(i).map(|m|m.range()))}))
    }
}

// Both startup and interactive searches use the same literal and ERE semantics.
pub fn search_matches(term:&str,text:&str,case:bool,regex:bool)->Result<Vec<Match>,String>{
    if regex{return Pattern::new(term,!case)?.matches(text)}
    let re=regex::RegexBuilder::new(&regex::escape(term)).case_insensitive(!case).build().map_err(|e|e.to_string())?;
    Ok(re.find_iter(text).map(|m|Match{groups:std::array::from_fn(|i|if i==0{Some(m.range())}else{None})}).collect())
}
impl Pattern{
    pub fn is_match(&self,text:&str)->bool{self.find_at(&Subject::new(text),0).ok().flatten().is_some()}
    pub fn matches(&self,text:&str)->Result<Vec<Match>,String>{
        let subject=Subject::new(text);let mut at=0;let mut result=Vec::new();
        while let Some(m)=self.find_at(&subject,at)?{
            let range=m.range();result.push(m);
            if range.start==range.end{
                let Some(next)=subject.advance(range.end)else{break};at=next;
            }else{at=range.end;}
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(any(target_os="linux",target_os="android"))]
    #[test] fn posix_longest_utf8_and_backrefs(){
        let p=Pattern::new("(a|ab)",false).unwrap();
        let m=p.matches("ab").unwrap();assert_eq!(m[0].range(),0..2);
        assert_eq!(m[0].expand("ab",r"<\1>"),"<ab>");
        let p=Pattern::new(".",false).unwrap();
        assert_eq!(p.matches("é猫").unwrap().iter().map(Match::range).collect::<Vec<_>>(),vec![0..2,2..5]);
    }
    #[test] fn line_anchors_and_empty_matches(){
        let m=Pattern::new("^",false).unwrap().matches("one\ntwo").unwrap();
        assert_eq!(m.iter().map(Match::range).collect::<Vec<_>>(),vec![0..0,4..4]);
        assert!(Pattern::new("[",false).is_err());
    }
}
