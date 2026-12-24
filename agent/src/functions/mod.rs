mod host;
pub(crate) mod network;
mod payload;
mod pool;
pub mod routes;

use std::sync::Arc;

use crate::firecracker::runtime::FirecrackerRuntime;
use host::MicrovmHost;
use pool::{FunctionPool, MemoryBudget};

pub type NodeFunctions = FunctionPool<MicrovmHost>;

pub fn start(firecracker: Arc<FirecrackerRuntime>) -> Arc<NodeFunctions> {
    let functions = unstarted(firecracker);
    tokio::spawn(functions.clone().reap());
    functions
}

pub(crate) fn unstarted(firecracker: Arc<FirecrackerRuntime>) -> Arc<NodeFunctions> {
    Arc::new(FunctionPool::new(
        MicrovmHost::new(firecracker),
        MemoryBudget::of_node(),
    ))
}
