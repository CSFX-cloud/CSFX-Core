FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c

ARG TARGETARCH
ARG RKE2_VERSION=v1.37.4+rke2r1
ARG RKE2_SHA256_AMD64=8af15059d5073d958b6f235357a4e80833aa564b795c98a0912c515b22349d70
ARG RKE2_SHA256_ARM64=d8717cbe0b37c24c28de113558dd82613a632e766bab5637ed32e0884e41fd8d

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates conntrack curl ethtool iproute2 iptables kmod mount socat util-linux \
    && rm -rf /var/lib/apt/lists/*

RUN set -eu; \
    case "$TARGETARCH" in \
        amd64) checksum="$RKE2_SHA256_AMD64" ;; \
        arm64) checksum="$RKE2_SHA256_ARM64" ;; \
        *) exit 1 ;; \
    esac; \
    release="$(printf '%s' "$RKE2_VERSION" | sed 's/+/%2B/')"; \
    curl -fsSL -o /tmp/rke2.tar.gz "https://github.com/rancher/rke2/releases/download/$release/rke2.linux-$TARGETARCH.tar.gz"; \
    echo "$checksum  /tmp/rke2.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/rke2.tar.gz -C /usr/local; \
    rm /tmp/rke2.tar.gz

COPY --chmod=0755 start-node.sh /usr/local/bin/csfx-start-node

ENTRYPOINT ["/usr/local/bin/csfx-start-node"]
