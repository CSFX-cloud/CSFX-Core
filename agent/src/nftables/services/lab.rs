use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use super::{script, Listener, VirtualService};
use crate::nftables::{apply_bridge_rules, apply_script, BridgeRules};

const VIP: &str = "10.210.0.254";
const ATTEMPTS: usize = 40;
const SERVER: &str = "import socket, sys\n\
    server = socket.create_server((sys.argv[1], int(sys.argv[2])))\n\
    while True:\n\
    \x20   client = server.accept()[0]\n\
    \x20   client.sendall(sys.argv[1].encode())\n\
    \x20   client.close()";

const SETUP: &[&str] = &[
    "sysctl -qw net.ipv4.ip_forward=1",
    "ip link add csfxrgsvc0 type bridge",
    "ip addr add 10.210.0.1/24 dev csfxrgsvc0",
    "ip link set csfxrgsvc0 up",
    "ip link add csfxrgsvc1 type bridge",
    "ip addr add 10.211.0.1/24 dev csfxrgsvc1",
    "ip link set csfxrgsvc1 up",
];

struct Lab {
    servers: Vec<Child>,
}

fn shell(command: &str) -> bool {
    Command::new("sh")
        .args(["-c", command])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run(command: &str) {
    assert!(shell(command), "lab command failed: {command}");
}

fn attach(name: &str, bridge: &str, address: &str, gateway: &str) {
    run(&format!("ip netns add {name}"));
    run(&format!(
        "ip link add {name}0 type veth peer name {name}1 netns {name}"
    ));
    run(&format!("ip link set {name}0 master {bridge}"));
    run(&format!("ip link set {name}0 up"));
    run(&format!("ip -n {name} addr add {address}/24 dev {name}1"));
    run(&format!("ip -n {name} link set {name}1 up"));
    run(&format!("ip -n {name} route add default via {gateway}"));
}

fn serve(namespace: Option<&str>, address: &str, port: u16) -> Child {
    let mut command = match namespace {
        Some(name) => {
            let mut command = Command::new("ip");
            command.args(["netns", "exec", name, "python3"]);
            command
        }
        None => Command::new("python3"),
    };
    command
        .args(["-c", SERVER, address, &port.to_string()])
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn answer(namespace: &str, port: u16) -> Option<String> {
    let probe = format!(
        "import socket; print(socket.create_connection(('{VIP}', {port}), 2).recv(64).decode())"
    );
    let output = Command::new("ip")
        .args(["netns", "exec", namespace, "python3", "-c", &probe])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

impl Lab {
    fn build() -> Self {
        SETUP.iter().for_each(|command| run(command));
        attach("svcclient", "csfxrgsvc0", "10.210.0.2", "10.210.0.1");
        attach("svcone", "csfxrgsvc0", "10.210.0.3", "10.210.0.1");
        attach("svctwo", "csfxrgsvc0", "10.210.0.4", "10.210.0.1");
        attach("svcother", "csfxrgsvc1", "10.211.0.2", "10.211.0.1");
        run(&format!("ip addr add {VIP}/32 dev csfxrgsvc0"));
        let servers = vec![
            serve(Some("svcone"), "10.210.0.3", 8080),
            serve(Some("svctwo"), "10.210.0.4", 8080),
            serve(None, "0.0.0.0", 9999),
        ];
        std::thread::sleep(Duration::from_secs(2));
        Lab { servers }
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        for server in &mut self.servers {
            let _ = server.kill();
        }
        shell("nft delete table inet csfx; nft delete table ip csfx_nat");
        for name in ["svcclient", "svcone", "svctwo", "svcother"] {
            shell(&format!("ip netns del {name}"));
        }
        shell("ip link del csfxrgsvc0; ip link del csfxrgsvc1");
    }
}

fn web(backends: &[&str]) -> VirtualService {
    VirtualService {
        vip: VIP.parse().unwrap(),
        listeners: vec![Listener {
            port: 80,
            target_port: 8080,
            backends: backends
                .iter()
                .map(|address| address.parse::<Ipv4Addr>().unwrap())
                .collect(),
        }],
    }
}

async fn publish(service: VirtualService) {
    apply_script(&script("lab", &["csfxrgsvc0".to_string()], &[service]))
        .await
        .unwrap();
}

fn reached() -> HashSet<String> {
    (0..ATTEMPTS)
        .filter_map(|_| answer("svcclient", 80))
        .collect()
}

#[tokio::test]
async fn services_balance_and_stay_inside_their_group() {
    if std::env::var("CSFX_ISOLATION_TEST").is_err() {
        return;
    }
    let _lab = Lab::build();
    let bridges = ["csfxrgsvc0", "csfxrgsvc1"].map(|name| BridgeRules {
        name: name.to_string(),
        mesh_iface: None,
    });
    apply_bridge_rules(&bridges).await.unwrap();
    publish(web(&["10.210.0.3", "10.210.0.4"])).await;

    assert_eq!(
        reached(),
        HashSet::from(["10.210.0.3".to_string(), "10.210.0.4".to_string()])
    );
    assert_eq!(
        answer("svcother", 80),
        None,
        "foreign group reached the vip"
    );
    assert_eq!(
        answer("svcclient", 9999),
        None,
        "an undeclared port is open"
    );

    publish(web(&["10.210.0.4"])).await;
    assert_eq!(reached(), HashSet::from(["10.210.0.4".to_string()]));
}
