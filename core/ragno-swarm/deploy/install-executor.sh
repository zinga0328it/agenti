#!/bin/bash
set -euo pipefail
umask 077

if [[ $EUID -ne 0 || $# -ne 2 ]]; then
  printf 'usage: sudo -n %s /path/to/clean/ragno-swarm-release /absolute/photaxon-root\n' "$0" >&2
  exit 2
fi

release=$(realpath -e -- "$1")
project_root=$(realpath -e -- "$2")
[[ "$2" == "$project_root" && "$2" == /* && ! -L "$2" && -d "$project_root/rust/src" ]]
[[ $(stat -c %u "$project_root") -eq $(id -u ragno) ]]
[[ -f $release/deploy/dispatch-job && ! -L $release/deploy/dispatch-job ]]
[[ -f $release/deploy/run-job && ! -L $release/deploy/run-job ]]
[[ -f $release/deploy/ale-swarm-job@.service && ! -L $release/deploy/ale-swarm-job@.service ]]

installed_unit=/etc/systemd/system/ale-swarm-job@.service
if ! cmp -s "$release/deploy/ale-swarm-job@.service" "$installed_unit"; then
  printf 'The installed job unit differs; refusing implicit systemd changes.\n' >&2
  exit 1
fi

/usr/bin/python3 -c 'import ast,pathlib,sys; ast.parse(pathlib.Path(sys.argv[1]).read_text())' "$release/deploy/dispatch-job"
/bin/bash -n "$release/deploy/run-job"
systemd-analyze verify "$installed_unit"

install_dir=/usr/local/libexec/ale-swarm-lab
[[ -d $install_dir && ! -L $install_dir ]]
backup_root=/var/backups/ale-swarm-lab-executor/$(date -u +%Y%m%dT%H%M%SZ)
install -d -o root -g root -m 0700 "$backup_root"
project_config=/var/lib/ale-swarm-lab/photaxon-root
[[ -d /var/lib/ale-swarm-lab && ! -L /var/lib/ale-swarm-lab ]]
if [[ -e $project_config || -L $project_config ]]; then
  [[ -f $project_config && ! -L $project_config ]]
  cp -a -- "$project_config" "$backup_root/photaxon-root"
fi
printf '%s\n' "$project_root" > "$backup_root/photaxon-root.new"
chown root:root "$backup_root/photaxon-root.new"
chmod 0600 "$backup_root/photaxon-root.new"
install -o root -g root -m 0600 "$backup_root/photaxon-root.new" "$project_config.new"
mv -f -- "$project_config.new" "$project_config"
for name in dispatch-job run-job; do
  [[ -f $install_dir/$name && ! -L $install_dir/$name ]]
  cp -a -- "$install_dir/$name" "$backup_root/$name"
  install -o root -g root -m 0755 "$release/deploy/$name" "$install_dir/$name.new"
  mv -f -- "$install_dir/$name.new" "$install_dir/$name"
done

/usr/bin/python3 -c 'import ast,pathlib,sys; ast.parse(pathlib.Path(sys.argv[1]).read_text())' "$install_dir/dispatch-job"
/bin/bash -n "$install_dir/run-job"
printf 'EXECUTOR_INSTALLED\nBACKUP=%s\n' "$backup_root"
