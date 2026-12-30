#!/bin/bash
# Đĩa mẫu MBR cho máy BIOS. Dùng: make-disk-mbr.sh -mbr | -mbr1
# -mbr : System Reserved (active), C:, ổ logic D: (vùng tạm), ổ logic mồi.   -mbr1: C: (active), D:, mồi.
set -euo pipefail
K=$1; O=/fast/caiwin/disk$K; mkdir -p $O; cd $O; ln -sf ../disk/install.wim .
rm -f base.raw; truncate -s 100G base.raw
if [ $K = -mbr ]; then SIG=0xca1b0001; B=1 W=2; H=$',500M,7,*\n,40G,7'; else SIG=0xca1b0002; B=1 W=1; H=',40G,7,*'; fi
printf 'label: dos\nlabel-id: %s\n%s\n,,E\n,10G,7\n,40G,7\n' $SIG "$H" | /usr/sbin/sfdisk -q base.raw
sec() { /usr/sbin/sfdisk -J base.raw | python3 -c "import json,sys; print([p for p in json.load(sys.stdin)['partitiontable']['partitions'] if p['node'].endswith('raw$1')][0]['$2'])"; }
off() { echo $(( $(sec $1 start) * 512 )); }; size() { echo $(( $(sec $1 size) * 512 )); }
ref() { echo "{\"style\":\"mbr\",\"disk_signature\":$((SIG)),\"offset\":$(off $1),\"size\":$(size $1)}"; }
echo "{\"version\":1,\"id\":\"mau\",\"target\":$(ref $W),\"boot\":$(ref $B),\"image\":{\"file\":\"install.wim\",\"index\":1,\"sha256\":\"$(python3 -c 'import json; print(json.load(open("../disk/job.json"))["image"]["sha256"])')\"},\"unattend\":\"unattend.xml\",\"pe_boot_entry\":null}" > job.json
echo "du lieu khach $(date +%s)" > moi.txt; touch sysres.txt
part() {
  local n=$1 label=$2; shift 2; rm -f part.ntfs; truncate -s $(size $n) part.ntfs
  /usr/sbin/mkntfs -F -Q -q -L $label -p $(sec $n start) -H 255 -S 63 part.ntfs
  local m; m=$(mktemp -d /tmp/caiwin-mnt-XXXX); echo "$SUDO_PASS" | sudo -S -p '' mount -t ntfs-3g -o loop,uid=1000,gid=1000 part.ntfs $m
  mkdir -p $m/CaiWin.tmp; for f in "$@"; do cp "$f" $m/CaiWin.tmp/; done
  echo "$SUDO_PASS" | sudo -S -p '' umount $m; rmdir $m
  dd if=part.ntfs of=base.raw bs=1M conv=sparse,notrunc oflag=seek_bytes seek=$(off $n) status=none; rm -f part.ntfs
}
part $B KHOIDONG sysres.txt
part 5 STAGE install.wim job.json ../unattend.xml
part 6 MOI moi.txt
{ off 5; size 5; off 6; size 6; } | paste -sd' ' > layout.txt
cat job.json layout.txt; /usr/sbin/sfdisk -l base.raw | tail -n 7; echo "make-disk-mbr OK"
