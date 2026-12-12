use super::{tasks::Task, windows};
use anova_core::*;
use std::{fs::{self,File},io::{self,Read,Write},path::{Path,PathBuf,Component},os::windows::fs::{MetadataExt,OpenOptionsExt},time::SystemTime,sync::Arc};

fn invalid(message:&str)->io::Error{io::Error::new(io::ErrorKind::InvalidInput,message.to_owned())}
fn name_ok(name:&str)->io::Result<()> {
 let stem=name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
 if name.is_empty()||name.ends_with(['.',' '])||name.chars().any(|c|c<' '||r#"<>:"/\|?*"#.contains(c))||name.encode_utf16().count()>255||
 matches!(stem.as_str(),"AUX"|"CON"|"NUL"|"PRN"|"CONIN$"|"CONOUT$")||
 ["COM","LPT"].iter().any(|prefix|stem.strip_prefix(prefix).is_some_and(|n|n.chars().count()==1&&"0123456789¹²³".contains(n))){
 return Err(invalid("Invalid or reserved Windows name"))
 }Ok(())
}
fn guard(p:&Path)->io::Result<()>{
 if !p.is_absolute()||p.file_name().is_none()||p.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir))||
 p.ancestors().any(|a|a.file_name().and_then(|s|s.to_str()).is_some_and(|n|name_ok(n).is_err()||n.eq_ignore_ascii_case("$Recycle.Bin")||n.eq_ignore_ascii_case("System Volume Information"))){
 return Err(invalid("Unsafe operation path"))
 }
 Ok(())
}
#[derive(Debug,PartialEq,Clone)]
struct Stamp {id:(u32,u64),dir:bool,len:u64,modified:SystemTime}
fn stamp(p:&Path)->io::Result<Stamp>{
 let m=fs::symlink_metadata(p)?;
 if m.file_attributes()&1024!=0||!(m.is_file()||m.is_dir()){return Err(invalid("Links and reparse points are unsupported"))}
 Ok(Stamp{id:windows::identity(p)?,dir:m.is_dir(),len:m.len(),modified:m.modified()?})
}
fn existing(p:&Path)->io::Result<Option<Stamp>>{
 match stamp(p){Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),other=>other.map(Some)}
}
fn unchanged(p:&Path,s:&Stamp)->io::Result<()>{
 if &stamp(p)?!=s{return Err(invalid("Item changed during operation"))}Ok(())
}
fn alternate(p:&Path)->io::Result<PathBuf>{
 for n in 2..100_002{
 let mut name=p.file_stem().ok_or_else(||invalid("Missing name"))?.to_owned();
 name.push(format!(" ({n})"));
 if let Some(ext)=p.extension(){name.push(".");name.push(ext)}
 let path=p.with_file_name(name);
 if existing(&path)?.is_none(){return Ok(path)}
 }
 Err(invalid("No free name"))
}
fn context(op:&'static str,p:&Path,e:io::Error)->OperationError{OperationError::new(op,Some(p.to_owned()),e)}
impl Task<'_>{
 pub fn execute(&mut self,op:FileOperation)->Result<(),OperationError>{
 use FileOperation::*;
 self.check().map_err(|e|OperationError::new("Start",None,e))?;
 self.result.progress.total=1;
 match op{
 Clipboard(snapshot,mode)=>{let paths=Arc::new(snapshot.paths()); self.result.progress.total=paths.len();self.result.progress.items=paths.len(); self.result.clipboard=Some(ClipboardState{paths,mode});return Ok(())}
 Create{parent,name,directory}=>{
 let path=parent.join(&name);
 name_ok(&name).and_then(|_|guard(&path)).and_then(|_|if directory{fs::create_dir(&path)}else{File::create_new(&path).map(drop)}).map_err(|e|context("Create",&path,e))?;
 self.result.effects.push(path.clone()); self.result.select=Some(path)
 }
 Rename(src,name)=>{
 let dest=src.with_file_name(&name);
 name_ok(&name).and_then(|_|guard(&src)).and_then(|_|stamp(&src)).and_then(|_|windows::rename(&src,&dest,false)).map_err(|e|context("Rename",&src,e))?;
 self.result.effects.extend([src,dest.clone()]);self.result.select=Some(dest)
 }
 Open(path)=>{guard(&path).and_then(|_|stamp(&path)).and_then(|_|windows::shell(&path,false)).map_err(|e|context("Open",&path,e))?}
 Delete(snapshot,mode)=>{
 let paths=snapshot.paths();self.result.progress.total=paths.len();
 for p in paths{
 if self.check().is_err(){break}
 let r=guard(&p).and_then(|_|self.erase(&p,mode));
 self.record(&p,"Delete",r);
 }return Ok(())
 }
 Paste(board,parent)=>{
 let moving=board.mode==ClipboardMode::Cut;
 self.result.progress.total=board.paths.len();
 let mut moved=vec![];
 for p in board.paths.iter(){
 if self.check().is_err(){break}
 let skipped=self.result.progress.skipped;
 let r=guard(p).and_then(|_|{
 let dest=parent.join(p.file_name().ok_or_else(||invalid("Missing name"))?);
 guard(&dest)?;
 let s=stamp(p)?;
 if s.dir{
 for a in fs::canonicalize(&parent)?.ancestors(){
 if windows::identity(a)?==s.id{return Err(invalid("Destination inside source"))}
 }
 }else if board.paths.len()==1{self.result.progress.size=Some(s.len)}
 self.transfer(p,&dest,moving,0)
 });
 if moving && r.is_ok()&&skipped==self.result.progress.skipped{moved.push(p.clone())}
 self.record(p,if moving{"Move"}else{"Copy"},r)
 }
 if moving{self.result.clipboard=Some(board.remaining(&moved))}
 return Ok(())
 }
 }
 self.result.progress.items=1;Ok(())
 }
 fn record(&mut self,path:&Path,action:&'static str,r:io::Result<()>){
 match r{Ok(())=>self.result.progress.items+=1,Err(e)=>self.result.errors.push(context(action,path,e))}
 self.publish(false)
 }
 fn walk(&self,p:&Path,depth:usize,list:&mut Vec<(PathBuf,Stamp)>)->io::Result<()>{
 self.check()?;guard(p)?;
 if depth>256{return Err(invalid("Directory nesting limit"))}
 let s=stamp(p)?;
 if s.dir{for child in fs::read_dir(p)?{self.walk(&child?.path(),depth+1,list)?}}
 list.push((p.to_owned(),s));Ok(())
 }
 fn erase(&mut self,p:&Path,mode:DeleteMode)->io::Result<()>{
 let mut list=vec![];self.walk(p,0,&mut list)?;
 self.check()?;
 if mode==DeleteMode::Recycle{
 if let Some((_,s))=list.last(){unchanged(p,s)?}
 windows::shell(p,true)?;
 self.result.effects.push(p.to_owned())
 }else{
 for (item,s) in list{
 self.check()?;
 if s.dir{if stamp(&item)?.id!=s.id{return Err(invalid("Directory replaced"))}fs::remove_dir(&item)?}else{unchanged(&item,&s)?;fs::remove_file(&item)?}
 self.result.effects.push(item)
 }
 }Ok(())
 }
}
