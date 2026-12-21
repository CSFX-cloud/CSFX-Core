pub mod init;
pub mod slot;

pub use init::{init_ceph, CephManager};
pub use slot::CephSlot;
