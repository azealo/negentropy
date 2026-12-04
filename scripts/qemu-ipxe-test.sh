#!/usr/bin/env bash
set -euo pipefail

# Boot a blank UEFI virtual disk via QEMU + OVMF + iPXE against Negentropy's HTTP endpoint.
# Run inside `nix develop` so NEGENTROPY_OVMF_FD and NEGENTROPY_IPXE_DIR are set.

WORK_DIR="${WORK_DIR:-/tmp/negentropy-qemu-test}"
DISK_IMG="$WORK_DIR/target.qcow2"
TFTP_DIR="$WORK_DIR/tftp"
HTTP_PORT="${NEGENTROPY_HTTP_PORT:-8080}"
BOOT_URL="http://10.0.2.2:${HTTP_PORT}/ipxe/boot.ipxe?mac=52:54:00:12:34:56&arch=x86_64"

if [ -z "${NEGENTROPY_OVMF_FD:-}" ] || [ -z "${NEGENTROPY_IPXE_DIR:-}" ]; then
  echo "Run this script inside 'nix develop' so NEGENTROPY_OVMF_FD and NEGENTROPY_IPXE_DIR are exported."
  exit 1
fi

mkdir -p "$TFTP_DIR"
if [ ! -f "$DISK_IMG" ]; then
  qemu-img create -f qcow2 "$DISK_IMG" 12G
fi

cp -f "$NEGENTROPY_IPXE_DIR/ipxe.efi" "$TFTP_DIR/ipxe.efi"

echo "Starting QEMU UEFI PXE client..."
echo "Chainload URL (in iPXE shell if SLIRP loops): chain $BOOT_URL"
exec qemu-system-x86_64 \
  -m 4096 \
  -smp 2 \
  -enable-kvm \
  -bios "$NEGENTROPY_OVMF_FD" \
  -drive "file=$DISK_IMG,format=qcow2,if=virtio" \
  -netdev "user,id=net0,tftp=$TFTP_DIR,bootfile=/ipxe.efi" \
  -device "virtio-net-pci,netdev=net0,mac=52:54:00:12:34:56" \
  -nographic
