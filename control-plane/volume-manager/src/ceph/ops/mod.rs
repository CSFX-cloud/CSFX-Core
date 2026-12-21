pub mod init;
pub mod slot;

pub use init::{init_ceph, init_ceph_with, CephManager};
pub use slot::CephSlot;
