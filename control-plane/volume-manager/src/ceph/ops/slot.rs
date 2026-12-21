use std::sync::{Arc, RwLock};

use super::CephManager;

#[derive(Clone, Default)]
pub struct CephSlot(Arc<RwLock<Option<Arc<CephManager>>>>);

impl CephSlot {
    pub fn get(&self) -> Option<Arc<CephManager>> {
        self.0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set(&self, manager: Arc<CephManager>) {
        *self
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(manager);
    }
}
