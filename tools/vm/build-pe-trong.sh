#!/bin/bash
# WinPE trống cho test-winpe.py: khởi động xong thì chạy kit.cmd ở gốc ổ USB. Chạy trên aicenter.
set -euo pipefail
cd /fast/caiwin/pe
cp --reflink=auto iso-files/sources/boot.wim boot-trong.wim
printf '[LaunchApps]\r\n%%SYSTEMROOT%%\\System32\\wpeinit.exe\r\n%%SYSTEMROOT%%\\System32\\cmd.exe, /c %%SYSTEMDRIVE%%\\thu.cmd\r\n' > trong.ini
printf '@echo off\r\n:lai\r\nfor %%%%d in (C D E F G H I J K L) do if exist %%%%d:\\kit.cmd call %%%%d:\\kit.cmd %%%%d:\r\nping -n 3 127.0.0.1 >nul\r\ngoto lai\r\n' > thu.cmd
wimlib-imagex update boot-trong.wim 2 <<CMD
add trong.ini /Windows/System32/winpeshl.ini
add thu.cmd /thu.cmd
CMD
I=boot-trong.img; rm -f $I; truncate -s 1200M $I
sgdisk -n 1:2048:0 -t 1:ef00 $I >/dev/null
/usr/sbin/mkfs.vfat -F 32 --offset 2048 $I $(( (1200*1024*1024 - 2*1024*1024) / 1024 )) >/dev/null
docker run --rm -v "$PWD:/w" -w /w alpine:3 sh -ec '
  apk add -q mtools; export MTOOLS_SKIP_CHECK=1; I=boot-trong.img@@1M
  mcopy -s -i $I iso-files/boot iso-files/efi iso-files/bootmgr.efi ::/
  mmd -i $I ::/sources; mcopy -i $I boot-trong.wim ::/sources/boot.wim'
echo "build-pe-trong OK"
