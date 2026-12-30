#!/bin/bash
# Tạo đĩa mẫu base.raw: EFI, MSR, WINDOWS (đích), STAGE (vùng tạm), MOI (mồi, cùng cỡ với đích).
# GUID cố định để job.json cũng cố định. Chỉ cần chạy lại khi đổi bố cục hoặc file cài.
set -euo pipefail
cd /fast/caiwin && mkdir -p disk && cd disk
[ -f install.wim ] || wimlib-imagex export ../src/sources/install.wim 6 install.wim >/dev/null
SHA=$(sha256sum install.wim | cut -d' ' -f1)
D=11111111-1111-4111-8111-111111111111; E=22222222-2222-4222-8222-222222222222
W=33333333-3333-4333-8333-333333333333
rm -f base.raw; truncate -s 100G base.raw
sgdisk -U $D -n 1:2048:+100M -t 1:ef00 -u 1:$E -n 2:0:+16M -t 2:0c01 -n 3:0:+40G -t 3:0700 -u 3:$W \
  -n 4:0:+10G -t 4:0700 -n 5:0:+40G -t 5:0700 base.raw >/dev/null
info() { sgdisk -i $1 base.raw | awk -v k="$2" '$0 ~ k {print $3}'; }
off() { echo $(( $(info $1 'First sector') * 512 )); }
size() { echo $(( ($(info $1 'Last sector') - $(info $1 'First sector') + 1) * 512 )); }
/usr/sbin/mkfs.vfat -F 32 -s 1 -h 2048 --offset $(info 1 'First sector') base.raw $(( $(size 1) / 1024 )) >/dev/null
cat > job.json <<J
{"version":1,"id":"mau",
 "target":{"style":"gpt","disk_guid":"$D","partition_guid":"$W","offset":$(off 3),"size":$(size 3)},
 "efi":{"style":"gpt","disk_guid":"$D","partition_guid":"$E","offset":$(off 1),"size":$(size 1)},
 "image":{"file":"install.wim","index":1,"sha256":"$SHA"},
 "unattend":"unattend.xml","pe_boot_entry":null}
J
echo "du lieu khach $(date +%s)" > moi.txt
part() { # số phân vùng, nhãn, các file chép vào CaiWin.tmp
  local n=$1 label=$2; shift 2; rm -f part.ntfs; truncate -s $(size $n) part.ntfs
  /usr/sbin/mkntfs -F -Q -q -L $label -p $(info $n 'First sector') -H 255 -S 63 part.ntfs
  local m; m=$(mktemp -d /tmp/caiwin-mnt-XXXX); echo "$SUDO_PASS" | sudo -S -p '' mount -t ntfs-3g -o loop,uid=1000,gid=1000 part.ntfs $m
  mkdir -p $m/CaiWin.tmp; for f in "$@"; do cp "$f" $m/CaiWin.tmp/; done
  echo "$SUDO_PASS" | sudo -S -p '' umount $m; rmdir $m
  dd if=part.ntfs of=base.raw bs=1M conv=sparse,notrunc oflag=seek_bytes seek=$(off $n) status=none; rm -f part.ntfs
}
part 4 STAGE install.wim job.json ../unattend.xml
part 5 MOI moi.txt
{ off 4; size 4; off 5; size 5; } | paste -sd' ' > layout.txt
cat job.json layout.txt; ls -lsh base.raw; echo "make-disk OK"
