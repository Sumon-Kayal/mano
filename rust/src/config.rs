// SPDX-License-Identifier: GPL-3.0-or-later
use std::{env,fs,io,path::{Path,PathBuf}};

#[derive(Clone,Debug)]
pub struct Config {
    pub numbers: bool,
    pub autoindent: bool,
    pub tabsize: usize,
    pub tabs_to_spaces: bool,
    pub backup: bool,
    pub cat: bool,
    pub view: bool,
}
impl Default for Config {
    fn default()->Self { Self {numbers:false,autoindent:false,tabsize:8,tabs_to_spaces:false,
        backup:false,cat:env::var_os("MANO_NO_CAT_BACKGROUND").is_none(),view:false} }
}
impl Config {
    pub fn read(&mut self,path:&Path)->io::Result<()> {
        let text=fs::read_to_string(path)?;
        for (idx,line) in text.lines().enumerate() {
            let mut parts=line.split_whitespace();
            let Some(action)=parts.next() else {continue};
            if action.starts_with('#') {continue}
            let enabled=match action {"set"=>true,"unset"=>false,_=>continue};
            match parts.next().unwrap_or("") {
                "linenumbers"=>self.numbers=enabled,
                "autoindent"=>self.autoindent=enabled,
                "tabstospaces"=>self.tabs_to_spaces=enabled,
                "backup"=>self.backup=enabled,
                "view"=>self.view=enabled,
                "tabsize" if enabled=>{
                    self.tabsize=parts.next().and_then(|x|x.parse::<usize>().ok())
                        .filter(|x|(1..=32).contains(x)).ok_or_else(||io::Error::new(
                            io::ErrorKind::InvalidData,format!("{}:{}: invalid tabsize",path.display(),idx+1)))?;
                }
                _=>{}
            }
        }
        Ok(())
    }
    pub fn defaults_from_disk(&mut self)->io::Result<()> {
        let system=Path::new("/etc/manorc");
        if system.is_file() {self.read(system)?;}
        let home=env::var_os("HOME").map(PathBuf::from);
        let local=home.as_ref().map(|p|p.join(".manorc"));
        let xdg=env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            .or_else(||home.as_ref().map(|p|p.join(".config")));
        if let Some(p)=local.filter(|p|p.is_file()) {self.read(&p)?;}
        else if let Some(p)=xdg.map(|p|p.join("mano/manorc")).filter(|p|p.is_file()) {self.read(&p)?;}
        Ok(())
    }
}
