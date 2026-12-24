use super::*;
use axum::http::{HeaderMap, Method, StatusCode};
use csfx_agent_api::functions::FunctionRuntime;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

struct FakeHost {
    started: AtomicUsize,
    stopped: Mutex<Vec<String>>,
    dead: Mutex<Vec<String>>,
    replies: Semaphore,
    ready: bool,
}

#[async_trait::async_trait]
impl InstanceHost for FakeHost {
    fn ready(&self) -> bool {
        self.ready
    }

    async fn start(&self, spec: &FunctionSpec) -> Result<String, StartFailure> {
        if spec.image == "broken" {
            return Err(anyhow::anyhow!("no such image").into());
        }
        let number = self.started.fetch_add(1, Ordering::SeqCst);
        Ok(format!("i-{number}"))
    }

    async fn is_alive(&self, instance: &str) -> bool {
        !self
            .dead
            .lock()
            .unwrap()
            .iter()
            .any(|dead| dead == instance)
    }

    async fn invoke(&self, _instance: &str, invocation: Invocation) -> Result<Reply> {
        anyhow::ensure!(invocation.path_and_query != "/crash", "crashed");
        self.replies.acquire().await?.forget();
        Ok(Reply {
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            body: Default::default(),
            log: Vec::new(),
        })
    }

    fn take_log(&self, _instance: &str) -> Vec<u8> {
        b"last words".to_vec()
    }

    async fn stop(&self, instance: &str) {
        self.stopped.lock().unwrap().push(instance.to_string());
    }
}

fn pool(total_mib: u64, replies: usize) -> Arc<FunctionPool<FakeHost>> {
    Arc::new(FunctionPool::new(
        FakeHost {
            started: AtomicUsize::new(0),
            stopped: Mutex::default(),
            dead: Mutex::default(),
            replies: Semaphore::new(replies),
            ready: true,
        },
        MemoryBudget {
            total_mib,
            available_mib: || 1 << 20,
        },
    ))
}

fn spec(image: &str) -> FunctionSpec {
    FunctionSpec {
        runtime: FunctionRuntime::Nodejs,
        image: image.to_string(),
        code_base64: None,
        env: HashMap::new(),
        memory_mib: 128,
        timeout_seconds: 1,
    }
}

fn call(path: &str) -> Invocation {
    Invocation {
        method: Method::GET,
        path_and_query: path.to_string(),
        headers: HeaderMap::new(),
        body: Default::default(),
    }
}

fn outcome(result: Result<Served, Rejection>) -> (Outcome, usize) {
    let rejection = result.err().expect("invocation must be rejected");
    (rejection.outcome, rejection.instances)
}

#[tokio::test]
async fn instances_are_reused_between_invocations() {
    let pool = pool(1024, 2);
    let version = Uuid::new_v4();
    assert_eq!(
        outcome(pool.invoke(version, 1, call("/")).await),
        (Outcome::Unregistered, 0)
    );
    pool.register(version, spec("node"));
    assert!(pool.invoke(version, 1, call("/")).await.unwrap().cold_start);
    assert!(!pool.invoke(version, 1, call("/")).await.unwrap().cold_start);
    assert_eq!(pool.host.started.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn parallel_invocations_respect_the_limits() {
    let pool = pool(256, 0);
    let version = Uuid::new_v4();
    pool.register(version, spec("node"));
    let busy = pool.clone();
    let first = tokio::spawn(async move { busy.invoke(version, 5, call("/")).await });
    let busy = pool.clone();
    let second = tokio::spawn(async move { busy.invoke(version, 5, call("/")).await });
    while pool.host.started.load(Ordering::SeqCst) < 2 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        outcome(pool.invoke(version, 2, call("/")).await),
        (Outcome::InstanceLimit, 2)
    );
    assert_eq!(
        outcome(pool.invoke(version, 5, call("/")).await),
        (Outcome::NodeCapacity, 2)
    );
    pool.host.replies.add_permits(2);
    assert!(first.await.unwrap().is_ok());
    assert!(second.await.unwrap().is_ok());
}

#[tokio::test(start_paused = true)]
async fn failed_and_overdue_instances_are_discarded() {
    let pool = pool(1024, 0);
    let version = Uuid::new_v4();
    pool.register(version, spec("node"));
    assert_eq!(
        outcome(pool.invoke(version, 1, call("/crash")).await),
        (Outcome::Failed, 0)
    );
    assert_eq!(
        outcome(pool.invoke(version, 1, call("/")).await),
        (Outcome::TimedOut, 0)
    );
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(*pool.host.stopped.lock().unwrap(), ["i-0", "i-1"]);
    let broken = Uuid::new_v4();
    pool.register(broken, spec("broken"));
    assert_eq!(
        outcome(pool.invoke(broken, 1, call("/")).await),
        (Outcome::Failed, 0)
    );
}

#[tokio::test]
async fn dead_idle_instances_are_replaced() {
    let pool = pool(1024, 2);
    let version = Uuid::new_v4();
    pool.register(version, spec("node"));
    pool.invoke(version, 1, call("/")).await.ok().unwrap();
    pool.host.dead.lock().unwrap().push("i-0".to_string());
    assert!(
        pool.invoke(version, 1, call("/"))
            .await
            .ok()
            .unwrap()
            .cold_start
    );
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(*pool.host.stopped.lock().unwrap(), ["i-0"]);
}

#[tokio::test]
async fn idle_instances_expire_but_warm_ones_stay() {
    let pool = pool(1024, 0);
    let version = Uuid::new_v4();
    pool.register(version, spec("node"));
    pool.keep_warm(version, 1).await.unwrap();
    pool.keep_warm(version, 2).await.unwrap();
    pool.keep_warm(version, 1).await.unwrap();
    assert_eq!(pool.host.started.load(Ordering::SeqCst), 2);

    let idle_since = Instant::now();
    let later = idle_since + IDLE_TIMEOUT + Duration::from_secs(1);
    pool.versions().get_mut(&version).unwrap().warm_until = later + WARM_LEASE;
    assert_eq!(pool.take_expired(idle_since).len(), 0);
    assert_eq!(pool.take_expired(later).len(), 1);
    assert_eq!(pool.take_expired(later).len(), 0);
    assert_eq!(pool.take_expired(later + WARM_LEASE).len(), 1);
    assert!(pool.versions().is_empty());
}

#[tokio::test]
async fn fencing_stops_every_idle_instance() {
    let pool = pool(1024, 0);
    let version = Uuid::new_v4();
    pool.register(version, spec("node"));
    pool.keep_warm(version, 2).await.unwrap();
    pool.stop_idle().await;
    assert_eq!(pool.host.stopped.lock().unwrap().len(), 2);
    assert_eq!(pool.versions()[&version].instances, 0);
}
