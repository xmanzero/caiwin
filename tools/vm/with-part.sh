#!/bin/bash
# Hiện một vùng của đĩa qcow2 thành file rồi chạy lệnh; chữ @ trong lệnh là đường dẫn file đó.
# Dùng (root): with-part.sh <đĩa> <offset> <dung lượng, 0 = hết> <ro|rw> lệnh... @ ...
# Cần root vì AppArmor của Ubuntu không cho người dùng thường gắn FUSE vào file.
set -euo pipefail
disk=$1 off=$2 size=$3 mode=$4; shift 4
ro=on; w=off; [ "$mode" = rw ] && { ro=off; w=on; }
d=$(mktemp -d /tmp/caiwin-part-XXXX); m=$d/part; : > "$m"
qemu-storage-daemon --blockdev driver=file,node-name=f,filename="$disk",read-only=$ro,locking=off \
  --blockdev driver=qcow2,node-name=q,file=f,read-only=$ro \
  --blockdev "driver=raw,node-name=r,file=q,offset=$off,read-only=$ro$([ "$size" != 0 ] && echo ",size=$size")" \
  --export type=fuse,id=e,node-name=r,mountpoint="$m",writable=$w & p=$!
trap 'kill $p 2>/dev/null; wait $p 2>/dev/null || true; rm -f "$m"; rmdir "$d"' EXIT
for _ in $(seq 100); do [ "$(stat -c %s "$m")" != 0 ] && break; kill -0 $p || exit 9; sleep 0.05; done
"${@/#@/$m}"
