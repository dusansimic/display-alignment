# Shared helpers for the vm:* mise tasks. Source this file.
: "${DA_WORKTREE_ID:?run through mise}"
ROOT="${MISE_PROJECT_ROOT:?run through mise}"
VM_DIR="$ROOT/.vm"
DOM="da-gnome-$DA_WORKTREE_ID"
URI="qemu:///session"
KEY="$VM_DIR/id_ed25519"
PORT_FILE="$VM_DIR/ssh-port"
export LIBVIRT_DEFAULT_URI="$URI"

vm_virsh() { virsh -c "$URI" "$@"; }

vm_exists() { vm_virsh dominfo "$DOM" >/dev/null 2>&1; }

vm_running() { [ "$(vm_virsh domstate "$DOM" 2>/dev/null)" = "running" ]; }

vm_port() { cat "$PORT_FILE"; }

vm_ssh_opts() {
  printf '%s\n' -i "$KEY" -p "$(vm_port)" \
    -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -o LogLevel=ERROR -o ConnectTimeout=5 -o IdentitiesOnly=yes
}

# Usage: vm_ssh [ssh args...] ; runs as tester.
vm_ssh() {
  local opts
  mapfile -t opts < <(vm_ssh_opts)
  ssh "${opts[@]}" tester@127.0.0.1 "$@"
}

# QMP command through libvirt. Usage: vm_qmp '<json>'
vm_qmp() { vm_virsh qemu-monitor-command "$DOM" "$1"; }
