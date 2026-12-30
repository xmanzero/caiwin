@echo off
rem Chay bang SYSTEM khi Windows trong may ao khoi dong. %1 = o vung tam, vi du D:
cd /d %1\CaiWin.tmp
if exist test.done goto sau
echo x> test.done
set STG=%1
if exist stage.txt set /p STG=<stage.txt
if exist them.txt set /p THEM=<them.txt
caiwin-cli.exe prepare --target C --stage %STG% --image install.wim --index 1 --pe pe.wim --sdi pe.sdi --unattend unattend.xml %THEM% > prepare.log 2>&1
rem Dat chuyen huong o dau dong: "ma=0>>" se bi hieu la luong so 0
>>caiwin.log echo [caiwin] prepare ma=%errorlevel%
bcdedit /enum all > bcd-truoc.txt
echo list volume> dp.txt
diskpart /s dp.txt > o-truoc.txt
shutdown /r /f /t 0
exit /b
:sau
rem Cho tac vu don dep cua caiwin (neu con) chay xong
ping -n 30 127.0.0.1 >nul
bcdedit /enum all > bcd-sau.txt
diskpart /s dp.txt > o-sau.txt
>>caiwin.log echo [caiwin] windows-chay-lai
shutdown /s /t 3
