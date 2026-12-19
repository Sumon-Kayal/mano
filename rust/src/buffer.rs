// SPDX-License-Identifier: GPL-3.0-or-later
// Native Rust editing model. Mano is derived from GNU nano; see AUTHORS and COPYING.
use std::{cell::{Cell,RefCell},collections::BTreeSet, ops::Range, path::PathBuf,rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug)]
struct Change {
    at:usize,
    after_at:usize,
    removed:Vec<char>,
    inserted:Vec<char>,
}
#[derive(Debug)]
struct Edit {
    changes:Vec<Change>,
    before:usize,
    after:usize,
    anchors_before:BTreeSet<usize>,
    anchors_after:BTreeSet<usize>,
}

#[derive(Debug, Default)]
pub struct Buffer {
    pub text: Vec<char>,
    pub cursor: usize,
    pub mark: Option<usize>,
    pub path: Option<PathBuf>,
    pub disk: Option<Vec<u8>>,
    pub unread: Option<std::fs::Metadata>,
    pub crlf: bool,
    pub cr: bool,
    pub byte_mode: bool,
    pub mixed_endings: bool,
    pub magic: Option<String>,
    pub top: usize,
    pub left: usize,
    pub preferred: Option<usize>,
    pub anchors: BTreeSet<usize>,
    pub lock: Option<crate::storage::FileLock>,
    clean: Vec<char>,
    dirty_cache:Cell<Option<bool>>,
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
    pub fn is_fifo(&self)->bool{self.unread.as_ref().is_some_and(crate::storage::is_fifo)}
    pub fn dirty(&self) -> bool {
        if let Some(dirty)=self.dirty_cache.get(){return dirty}
        let dirty=self.text!=self.clean;self.dirty_cache.set(Some(dirty));dirty
    }
    pub fn saved(&mut self) { self.clean.clone_from(&self.text);self.dirty_cache.set(Some(false)); }
    pub fn string(&self) -> String { self.text.iter().collect() }
    pub fn selection(&self) -> Option<Range<usize>> {
        self.mark.filter(|&m| m != self.cursor)
            .map(|m| m.min(self.cursor)..m.max(self.cursor))
    }
    pub fn revision(&self)->u64{self.revision}
    fn invalidate(&mut self){self.revision=self.revision.wrapping_add(1);*self.line_cache.get_mut()=None;self.dirty_cache.set(None);}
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
        self.replace_many(vec![(range,inserted)]);
    }
    // All ranges are in the original buffer. Apply a batch as one undoable
    // edit, without reconstructing the whole file for each individual match.
    pub fn replace_many(&mut self,mut replacements:Vec<(Range<usize>,Vec<char>)>){
        replacements.sort_by_key(|(r,_)|r.start);
        let mut changes=Vec::new();let mut previous=0;let mut after_end=0;
        for (r,inserted) in replacements{
            if r.start<previous || r.end<r.start || r.end>self.text.len(){return}
            if self.text[r.clone()]==inserted{continue}
            let after_at=after_end+r.start-previous;
            let removed=self.text[r.clone()].to_vec();
            previous=r.end;after_end=after_at+inserted.len();
            changes.push(Change{at:r.start,after_at,removed,inserted});
        }
        if changes.is_empty(){self.mark=None;return}
        let before=self.cursor;let anchors_before=self.anchors.clone();
        for c in changes.iter().rev(){self.shift_anchors(c.at,c.removed.len(),c.inserted.len());}
        self.apply(&changes,false);
        self.normalize_anchors();
        self.cursor=after_end;self.mark=None;self.preferred=None;self.redo.clear();
        self.undo.push(Edit{changes,before,after:self.cursor,anchors_before,anchors_after:self.anchors.clone()});
    }
    fn apply(&mut self,changes:&[Change],undo:bool){
        if changes.len()==1{
            let c=&changes[0];let (at,remove,insert)=if undo{(c.after_at,c.inserted.len(),&c.removed)}else{(c.at,c.removed.len(),&c.inserted)};
            self.text.splice(at..at+remove,insert.iter().copied());
        }else{
            let mut text=Vec::with_capacity(self.text.len());let mut offset=0;
            for c in changes{
                let (at,remove,insert)=if undo{(c.after_at,c.inserted.len(),&c.removed)}else{(c.at,c.removed.len(),&c.inserted)};
                text.extend_from_slice(&self.text[offset..at]);text.extend_from_slice(insert);offset=at+remove;
            }
            text.extend_from_slice(&self.text[offset..]);self.text=text;
        }
        self.invalidate();
    }
    fn normalize_anchors(&mut self){
        let anchors=self.anchors.iter().map(|&p|self.line_start(p.min(self.text.len()))).collect();self.anchors=anchors;
    }
    pub fn insert(&mut self, s: &str) {
        self.replace(self.selection().unwrap_or(self.cursor..self.cursor), s.chars().collect());
    }
    pub fn left_grapheme(&self) -> usize {
        if self.cursor==0{return 0}
        let start=self.line_start(self.cursor);
        if self.cursor==start{
            // A literal, unconverted CRLF is one grapheme, as is LF alone.
            return self.cursor-if self.cursor>=2 && self.text[self.cursor-2]=='\r'{2}else{1};
        }
        let s:String=self.text[start..self.cursor].iter().collect();
        self.cursor.saturating_sub(s.graphemes(true).next_back().map_or(0,|g|g.chars().count()))
    }
    pub fn right_grapheme(&self) -> usize {
        if self.cursor==self.text.len(){return self.cursor}
        let end=(self.line_end(self.cursor)+1).min(self.text.len());
        let s:String=self.text[self.cursor..end].iter().collect();
        self.cursor+s.graphemes(true).next().map_or(0,|g|g.chars().count())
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
    pub fn erase(&mut self,backward:bool,zap:bool) {
        let selected=if zap{self.selection()}else{None};
        let mark=if selected.is_some(){None}else{self.mark};
        let r=selected.unwrap_or_else(||if backward{self.left_grapheme()..self.cursor}else{self.cursor..self.right_grapheme()});
        if r.is_empty(){return}
        let mark=mark.map(|m|if m>=r.end{m-r.len()}else if m>r.start{r.start}else{m});
        self.replace(r,vec![]);
        self.mark=mark;
    }
    // Restore positions after an edit that preserves the logical cursor/mark.
    pub fn edit_positions(&mut self,cursor:usize,mark:Option<usize>){
        self.move_to(cursor);self.mark=mark.map(|m|m.min(self.text.len()));
        if let Some(edit)=self.undo.last_mut(){edit.after=self.cursor;}
    }
    #[cfg(test)]
    fn backspace(&mut self){self.erase(true,true)}
    #[cfg(test)]
    fn delete(&mut self){self.erase(false,true)}
    pub fn line_or_selection(&self) -> Range<usize> {
        self.selection().unwrap_or_else(|| {
            let end=self.line_end(self.cursor);
            self.line_start(self.cursor)..(end+usize::from(end<self.text.len()))
        })
    }
    pub fn undo(&mut self) {
        if let Some(e)=self.undo.pop() {
            self.apply(&e.changes,true);
            self.anchors.clone_from(&e.anchors_before);
            self.move_to(e.before); self.mark=None; self.redo.push(e);
        }
    }
    pub fn redo(&mut self) {
        if let Some(e)=self.redo.pop() {
            self.apply(&e.changes,false);
            self.anchors.clone_from(&e.anchors_after);
            self.move_to(e.after); self.mark=None; self.undo.push(e);
        }
    }
    pub fn word_left(&self,word:impl Fn(char)->bool) -> usize {
        let mut i=self.cursor;
        while i>0 && !word(self.text[i-1]) { i-=1; }
        while i>0 && word(self.text[i-1]) { i-=1; }
        i
    }
    pub fn word_right(&self,word:impl Fn(char)->bool,afterends:bool) -> usize {
        let mut i=self.cursor;
        if afterends {
            while i<self.text.len() && !word(self.text[i]) { i+=1; }
            while i<self.text.len() && word(self.text[i]) { i+=1; }
        }else{
            while i<self.text.len() && word(self.text[i]) { i+=1; }
            while i<self.text.len() && !word(self.text[i]) { i+=1; }
        }
        i
    }
    pub fn matching_bracket(&self, pairs:&str) -> Option<usize> {
        let ch=*self.text.get(self.cursor)?;
        let pairs:Vec<char>=pairs.chars().collect();
        if pairs.len()%2!=0{return None}
        let half=pairs.len()/2;
        let i=pairs.iter().position(|&c|c==ch)?;
        let (other,forward)=if i<half{(pairs[i+half],true)}else{(pairs[i-half],false)};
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn batch_replacements_preserve_anchors_and_undo(){
        let mut b=Buffer::from_text("a\nsecond\na\nlast");b.goto(1,0);b.toggle_anchor();b.goto(3,0);b.toggle_anchor();
        let anchors=b.anchors.clone();b.replace_many(vec![(0..1,"long".chars().collect()),(9..10,"xyz".chars().collect())]);
        assert_eq!(b.string(),"long\nsecond\nxyz\nlast");assert_eq!(b.anchors,BTreeSet::from([5,16]));
        b.undo();assert_eq!(b.string(),"a\nsecond\na\nlast");assert_eq!(b.anchors,anchors);
        b.redo();assert_eq!(b.string(),"long\nsecond\nxyz\nlast");
    }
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
    #[test] fn local_grapheme_navigation_across_raw_crlf(){
        let mut b=Buffer::from_text("a\r\n👨‍👩‍👧‍👦\nx");
        b.move_to(1);assert_eq!(b.right_grapheme(),3);
        b.move_to(3);assert_eq!(b.left_grapheme(),1);assert_eq!(b.right_grapheme(),10);
        assert!(!b.dirty());b.delete();assert!(b.dirty());b.undo();assert!(!b.dirty());
    }
    #[test] fn grapheme_deletion() {
        let mut b=Buffer::from_text("a👨‍👩‍👧‍👦e\u{301}");
        b.move_to(b.text.len());b.backspace();assert_eq!(b.string(),"a👨‍👩‍👧‍👦");
        b.backspace();assert_eq!(b.string(),"a");b.undo();assert_eq!(b.string(),"a👨‍👩‍👧‍👦");
    }
    #[test] fn empty_and_brackets() {
        let mut b=Buffer::default(); b.delete(); b.backspace();
        assert_eq!(&*b.lines(),&vec![0..0]);
        b.insert("([x])"); b.move_to(0); assert_eq!(b.matching_bracket("(<[{)>]}"),Some(4));
        let mut b=Buffer::from_text("««x»»");
        assert_eq!(b.matching_bracket("«»"),Some(4));
        b.move_to(4);assert_eq!(b.matching_bracket("«»"),Some(0));
        assert_eq!(b.matching_bracket("()"),None);
        let b=Buffer::from_text("<x>");
        assert_eq!(b.matching_bracket("(<[{)>]}"),Some(2));
    }
}
