#!/bin/bash
# Nạp pe-agent vào boot.wim và tạo ổ khởi động FAT32. Chạy trên aicenter.
set -euo pipefail
cd /fast/caiwin/pe
cp --reflink=auto iso-files/sources/boot.wim boot-new.wim
# wpeinit nhận thiết bị cắm-là-chạy trước khi agent chạy
printf '[LaunchApps]\r\n%%SYSTEMROOT%%\\System32\\wpeinit.exe\r\n%%SYSTEMDRIVE%%\\caiwin\\pe-agent.exe, 8\r\n' > winpeshl.ini
wimlib-imagex update boot-new.wim 2 <<CMD
add pe-agent.exe /caiwin/pe-agent.exe
add winpeshl.ini /Windows/System32/winpeshl.ini
CMD
rm -f boot.img; truncate -s 1200M boot.img
sgdisk -n 1:2048:0 -t 1:ef00 boot.img >/dev/null
/usr/sbin/mkfs.vfat -F 32 --offset 2048 boot.img $(( (1200*1024*1024 - 2*1024*1024) / 1024 )) >/dev/null
# Ổ thứ hai giả làm vùng tạm: có file đánh dấu, agent ghi caiwin.log vào đây
rm -f stage.img; truncate -s 100M stage.img
sgdisk -n 1:2048:0 -t 1:0700 stage.img >/dev/null
/usr/sbin/mkfs.vfat -F 32 --offset 2048 stage.img $(( (100*1024*1024 - 2*1024*1024) / 1024 )) >/dev/null
echo test > caiwin-stage.id
# mtools chạy trong container để không cài thêm gói lên máy chủ
docker run --rm -v "$PWD:/w" -w /w alpine:3 sh -ec '
  apk add -q mtools; export MTOOLS_SKIP_CHECK=1; I=boot.img@@1M
  mcopy -s -i $I iso-files/boot iso-files/efi iso-files/bootmgr.efi ::/
  mmd -i $I ::/sources; mcopy -i $I boot-new.wim ::/sources/boot.wim
  mcopy -i stage.img@@1M caiwin-stage.id ::/'
echo "build-pe OK"
