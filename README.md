<div align="center" style="text-align: center">

# CSFX-Core

### Unified Infrastructure Management Platform

[![Test](https://img.shields.io/github/actions/workflow/status/CSFX-cloud/CSFX-Core/test.yml?branch=main&label=Test&style=for-the-badge&logo=github)](https://github.com/CSFX-cloud/CSFX-Core/actions/workflows/test.yml)
[![Frontend](https://img.shields.io/github/actions/workflow/status/CSFX-cloud/CSFX-Core/frontend.yml?branch=main&label=Frontend&style=for-the-badge&logo=github&color=blueviolet)](https://github.com/CSFX-cloud/CSFX-Core/actions/workflows/frontend.yml)
[![Version](https://img.shields.io/github/v/release/CSFX-cloud/CSFX-Core?include_prereleases&style=for-the-badge&color=blue)](https://github.com/CSFX-cloud/CSFX-Core/releases)
[![License](https://img.shields.io/github/license/CSFX-cloud/CSFX-Core?style=for-the-badge&color=purple)](LICENSE)

</div>

> [!WARNING]
> **CSFX is under active development and not recommended for production use or as a secure system.**
> Once ready, announcements will be made in this repository.

---

## About

CSFX-Core is a distributed infrastructure platform built with Rust and SvelteKit. It manages nodes, containers, virtual machines, volumes, buckets, and networks from one web interface, CLI, and API, organized into isolated resource groups.

### Control plane

| Service | Responsibility |
| --- | --- |
| `api-gateway` | Central HTTP API and web UI, authentication (local, OIDC, 2FA), roles, vaults, audit logs, exports |
| `registry` | Node registration and agent tracking |
| `scheduler` | Workload placement across nodes |
| `failover-controller` | Node failure detection and workload rescheduling |
| `sdn-controller` | Overlay network and IP address management |
| `volume-manager` | Persistent volumes on Ceph |
| `object-storage` | S3-compatible buckets on Garage |
| `site-builder` | Builds and serves web apps from Git repositories |
| `csfx-updater` | Cluster updates rolled out in waves |
| `csfx-migrate` | Database migrations |

### Agent

`csfx-agent` runs on every node. It runs containers in Firecracker microVMs and virtual machines in QEMU, connects resource groups over WireGuard, isolates them with nftables, maps Ceph volumes, and reports metrics and logs to the control plane.

---

## Alpha Testing

CSFX runs on **NixOS**. The full stack is distributed as a bootable ISO image.

**Installation:**
1. Download the latest ISO from [CSFX-Infra Releases](https://github.com/CSFX-cloud/CSFX-Infra/releases)
2. Boot the target machine from the ISO, confirm the target disk by selecting Yes in the erase dialog, and wait for the reboot
3. Read the setup URL, setup code, and CA fingerprint from the node console
4. Open `https://<device-ip>:8000/setup`, compare the fingerprint with the browser certificate warning, and enter the setup code
5. Choose the organization name, administrator email and password, and a console PIN, then store the recovery key shown at the end

There are no default credentials. Setup can be completed once; use `csfx setup <url>` for the same flow from the CLI.

### SSH access

SSH is off by default. An administrator opens it for all nodes in Settings or with `csfx ssh enable [--hours <n> | --unlimited]` (default 8 hours). Only public keys of administrators are accepted, and the login user is `csfx`. `csfx ssh connect <node>` creates a short-lived key and connects.

### Console recovery

The node console offers a PIN-protected menu to show service status, reset an administrator password, disable SSH, and reboot. The recovery key shown during setup replaces the PIN if it is lost.

---

## License

Licensed under the **GNU Affero General Public License v3.0**.
See [LICENSE](LICENSE) for full terms.

<div align="center" style="text-align: center">
<sub>&copy; 2026 CSFX. Built for scale.</sub>
</div>
