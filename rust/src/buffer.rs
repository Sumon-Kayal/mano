// SPDX-License-Identifier: GPL-3.0-or-later
// Native Rust editing model. Mano is derived from GNU nano; see AUTHORS and COPYING.
use std::{cell::RefCell,collections::BTreeSet, ops::Range, path::PathBuf,rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug)]
struct Edit {
    at: usize,
    removed: Vec<char>,
    inserted: Vec<char>,
    before: usize,
    after: usize,
}

#[derive(Debug, Default)]
pub struct Buffer {
    pub text: Vec<char>,
    pub cursor: usize,
    pub mark: Option<usize>,
    pub path: Option<PathBuf>,
    pub disk: Option<Vec<u8>>,
    pub crlf: bool,
    pub cr: bool,
    pub byte_mode: bool,
    pub top: usize,
    pub left: usize,
    pub preferred: Option<usize>,
    pub anchors: BTreeSet<usize>,
    pub lock: Option<crate::storage::FileLock>,
    clean: Vec<char>,
    revision:u64,
    line_cache:RefCell<Option<Rc<Vec<Range<usize>>>>>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl Buffer {
    pub fn from_text(s: &str) -> Self {
        let text: Vec<char> = s.chars().collect();
        Self { clean: text.clone(), text, ..Self::default() }
    }
    pub fn dirty(&self) -> bool { self.text != self.clean }
    pub fn saved(&mut self) { self.clean.clone_from(&self.text); }
    pub fn string(&self) -> String { self.text.iter().collect() }
    pub fn selection(&self) -> Option<Range<usize>> {
        self.mark.filter(|&m| m != self.cursor)
            .map(|m| m.min(self.cursor)..m.max(self.cursor))
    }
    pub fn revision(&self)->u64{self.revision}
    fn invalidate(&mut self){self.revision=self.revision.wrapping_add(1);*self.line_cache.get_mut()=None;}
    pub fn line_start(&self,pos:usize)->usize{
        let lines=self.lines();let row=lines.partition_point(|r|r.start<=pos).saturating_sub(1);
        lines[row].start
    }
    pub fn line_end(&self,pos:usize)->usize{
        let lines=self.lines();let row=lines.partition_point(|r|r.start<=pos).saturating_sub(1);
        lines[row].end
    }
    pub fn lines(&self)->Rc<Vec<Range<usize>>>{
        if let Some(lines)=self.line_cache.borrow().as_ref(){return Rc::clone(lines)}
        let mut out=Vec::new();let mut start=0;
        for (i,&c) in self.text.iter().enumerate(){
            if c=='\n'{out.push(start..i);start=i+1;}
        }
        out.push(start..self.text.len());
        let out=Rc::new(out);
        *self.line_cache.borrow_mut()=Some(Rc::clone(&out));out
    }
    pub fn location(&self)->(usize,usize){
        let lines=self.lines();let row=lines.partition_point(|r|r.start<=self.cursor).saturating_sub(1);
        (row,self.cursor-lines[row].start)
    }
    pub fn goto(&mut self, row: usize, col: usize) {
        let lines=self.lines();
        let range=&lines[row.min(lines.len()-1)];
        self.cursor=range.start+col.min(range.len());
        self.preferred=None;
    }
    pub fn vertical(&mut self, delta: isize) {
        let (row,col)=self.location();
        let col=self.preferred.unwrap_or(col);
        self.goto(row.saturating_add_signed(delta),col);
        self.preferred=Some(col);
    }
    pub fn move_to(&mut self, pos: usize) {
        self.cursor=pos.min(self.text.len());
        self.preferred=None;
    }
    pub fn replace(&mut self, range: Range<usize>, inserted: Vec<char>) {
        if self.text[range.clone()] == inserted { self.mark=None; return; }
        let before=self.cursor;
        let at=range.start;
        let removed=self.text[range.clone()].to_vec();
        self.shift_anchors(at,removed.len(),inserted.len());
        self.text.splice(range, inserted.iter().copied());
        self.invalidate();
        self.cursor=at+inserted.len();
        self.mark=None;
        self.preferred=None;
        self.redo.clear();
        self.undo.push(Edit { at, removed, inserted, before, after:self.cursor });
    }
    pub fn insert(&mut self, s: &str) {
        self.replace(self.selection().unwrap_or(self.cursor..self.cursor), s.chars().collect());
    }
    pub fn left_grapheme(&self) -> usize {
        let s: String = self.text[..self.cursor].iter().collect();
        self.cursor.saturating_sub(s.graphemes(true).next_back().map_or(0, |g| g.chars().count()))
    }
    pub fn right_grapheme(&self) -> usize {
        let s: String = self.text[self.cursor..].iter().collect();
        self.cursor + s.graphemes(true).next().map_or(0, |g| g.chars().count())
    }
    pub fn toggle_anchor(&mut self) {
        let at=self.line_start(self.cursor);
        if !self.anchors.remove(&at) {self.anchors.insert(at);}
    }
    pub fn next_anchor(&self, backwards:bool)->Option<usize> {
        let at=self.line_start(self.cursor);
        if backwards {self.anchors.range(..at).next_back().or_else(||self.anchors.last()).copied()}
        else {self.anchors.range((std::ops::Bound::Excluded(at),std::ops::Bound::Unbounded)).next().or_else(||self.anchors.first()).copied()}
    }
    fn shift_anchors(&mut self, at:usize, removed:usize, inserted:usize) {
        self.anchors=self.anchors.iter().map(|&p| if p<at {p} else if p<at+removed {at} else {p-removed+inserted}).collect();
    }
    pub fn backspace(&mut self) {
        let r=self.selection().unwrap_or(self.left_grapheme()..self.cursor);
        if !r.is_empty() { self.replace(r,vec![]); }
    }
    pub fn delete(&mut self) {
        let r=self.selection().unwrap_or(self.cursor..self.right_grapheme());
        if !r.is_empty() { self.replace(r,vec![]); }
    }
    pub fn line_or_selection(&self) -> Range<usize> {
        self.selection().unwrap_or_else(|| {
            let end=self.line_end(self.cursor);
            self.line_start(self.cursor)..(end+usize::from(end<self.text.len()))
        })
    }
    pub fn undo(&mut self) {
        if let Some(e)=self.undo.pop() {
            self.shift_anchors(e.at,e.inserted.len(),e.removed.len());
            self.text.splice(e.at..e.at+e.inserted.len(), e.removed.iter().copied());
            self.invalidate();
            self.move_to(e.before); self.mark=None; self.redo.push(e);
        }
    }
    pub fn redo(&mut self) {
        if let Some(e)=self.redo.pop() {
            self.shift_anchors(e.at,e.removed.len(),e.inserted.len());
            self.text.splice(e.at..e.at+e.removed.len(),e.inserted.iter().copied());
            self.invalidate();
            self.move_to(e.after); self.mark=None; self.undo.push(e);
        }
    }
    pub fn word_left(&self) -> usize {
        let mut i=self.cursor;
        while i>0 && !word(self.text[i-1]) { i-=1; }
        while i>0 && word(self.text[i-1]) { i-=1; }
        i
    }
    pub fn word_right(&self) -> usize {
        let mut i=self.cursor;
        while i<self.text.len() && word(self.text[i]) { i+=1; }
        while i<self.text.len() && !word(self.text[i]) { i+=1; }
        i
    }
    pub fn matching_bracket(&self) -> Option<usize> {
        let ch=*self.text.get(self.cursor)?;
        let (other,forward)=match ch { '('=>(')',true), '['=>(']',true), '{'=>('}',true),
            ')'=>('(',false), ']'=>('[',false), '}'=>('{',false), _=>return None };
        let mut depth=0;
        let iter: Box<dyn Iterator<Item=usize>>=if forward {
            Box::new(self.cursor..self.text.len())
        } else { Box::new((0..=self.cursor).rev()) };
        for i in iter {
            if self.text[i]==ch { depth+=1; }
            if self.text[i]==other { depth-=1; if depth==0 { return Some(i); } }
        }
        None
    }
}
fn word(c:char)->bool { c.is_alphanumeric() || c=='_' }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn unicode_edit_and_undo() {
        let mut b=Buffer::from_text("aé\n猫");
        b.goto(1,1); b.insert("🙂"); assert_eq!(b.string(),"aé\n猫🙂");
        b.undo(); assert!(!b.dirty()); b.redo(); assert!(b.dirty());
        b.saved(); b.backspace(); b.undo(); assert!(!b.dirty());
    }
    #[test] fn selection_and_lines() {
        let mut b=Buffer::from_text("abc\nx\nlong");
        b.goto(0,3); b.vertical(1); assert_eq!(b.location(),(1,1));
        b.vertical(1); assert_eq!(b.location(),(2,3));
        b.mark=Some(0); b.insert("z"); assert_eq!(b.string(),"zg");
        b.undo(); assert_eq!(b.string(),"abc\nx\nlong");
    }
    #[test] fn line_index_invalidation(){
        let mut b=Buffer::from_text("abc\ndef");
        assert_eq!(b.lines().len(),2);b.move_to(1);b.insert("\n");
        assert_eq!(b.lines().len(),3);assert_eq!(b.location(),(1,0));
        b.undo();assert_eq!(b.lines().len(),2);b.redo();assert_eq!(b.lines().len(),3);
    }
    #[test] fn grapheme_deletion() {
        let mut b=Buffer::from_text("a👨‍👩‍👧‍👦e\u{301}");
        b.move_to(b.text.len());b.backspace();assert_eq!(b.string(),"a👨‍👩‍👧‍👦");
        b.backspace();assert_eq!(b.string(),"a");b.undo();assert_eq!(b.string(),"a👨‍👩‍👧‍👦");
    }
    #[test] fn empty_and_brackets() {
        let mut b=Buffer::default(); b.delete(); b.backspace();
        assert_eq!(&*b.lines(),&vec![0..0]);
        b.insert("([x])"); b.move_to(0); assert_eq!(b.matching_bracket(),Some(4));
    }
}
