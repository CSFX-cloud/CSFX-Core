#!/bin/sh
set -eu

role="$CSFX_RKE2_ROLE"
data=/var/lib/rancher
state="$data/node"

persist() {
    mkdir -p "$state/$1" "$2"
    mount --bind "$state/$1" "$2"
}

persist etc /etc/rancher
persist kubelet /var/lib/kubelet
persist cni /var/lib/cni
persist log /var/log
mount --make-rshared /var/lib/kubelet

mkdir -p /etc/rancher/rke2
printf '%s' "$CSFX_RKE2_CONFIG" > /etc/rancher/rke2/config.yaml

if [ "$role" = server ] && [ -n "${CSFX_RKE2_SERVER_CA_KEY:-}" ]; then
    tls="$data/rke2/server/tls"
    if [ ! -e "$tls/server-ca.key" ]; then
        mkdir -p "$tls"
        (
            umask 077
            printf '%s' "$CSFX_RKE2_SERVER_CA_KEY" > "$tls/server-ca.key"
            printf '%s' "$CSFX_RKE2_CLIENT_CA_KEY" > "$tls/client-ca.key"
        )
        printf '%s' "$CSFX_RKE2_SERVER_CA" > "$tls/server-ca.crt"
        printf '%s' "$CSFX_RKE2_CLIENT_CA" > "$tls/client-ca.crt"
    fi
fi

for setting in net/ipv4/ip_forward=1 net/bridge/bridge-nf-call-iptables=1 net/bridge/bridge-nf-call-ip6tables=1 \
    vm/overcommit_memory=1 kernel/panic=10 kernel/panic_on_oops=1 fs/inotify/max_user_instances=8192 fs/inotify/max_user_watches=524288; do
    echo "${setting#*=}" > "/proc/sys/${setting%=*}"
done

echo "+cpuset +cpu +io +memory +hugetlb +pids" > /sys/fs/cgroup/cgroup.subtree_control

export RKE2_TOKEN="$CSFX_RKE2_TOKEN"
unset CSFX_RKE2_CONFIG CSFX_RKE2_TOKEN CSFX_RKE2_SERVER_CA_KEY CSFX_RKE2_CLIENT_CA_KEY CSFX_RKE2_SERVER_CA CSFX_RKE2_CLIENT_CA
exec rke2 "$role"
