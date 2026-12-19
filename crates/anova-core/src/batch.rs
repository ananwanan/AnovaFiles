use crate::rename::RenamePlan;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectId(pub u64, pub [u8; 16]);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub id: ObjectId,
    pub created: i64,
    pub modified: i64,
    pub changed: i64,
    pub length: u64,
    pub directory: bool,
}
#[derive(Debug)]
pub struct BatchPlan {
    pub plan: RenamePlan,
    pub parent: PathBuf,
    pub root: ObjectId,
    pub stamps: Vec<FileStamp>,
    pub undo: bool,
}
