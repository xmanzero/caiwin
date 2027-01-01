# Chay o lan dang nhap dau tren may thu that: bat lai SSH, chi cho 192.168.110.6 va .254. Ghi ket qua ra sau-cai.log.
Start-Transcript "$PSScriptRoot\sau-cai.log"
for ($i = 0; $i -lt 60 -and !(Test-Connection 192.168.110.6 -Count 1 -Quiet) -and !(Test-NetConnection 1.1.1.1 -InformationLevel Quiet); $i++) { Start-Sleep 3 }
# Kho SSH tai tu Windows Update; may moi cai co the can thu vai lan.
for ($i = 0; $i -lt 5 -and !(Get-Service sshd -ErrorAction SilentlyContinue); $i++) { Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0; Start-Sleep 5 }
Set-Service sshd -StartupType Automatic; Start-Service sshd
$f = "$env:ProgramData\ssh\administrators_authorized_keys"
Copy-Item "$PSScriptRoot\ssh-key.txt" $f -Force
icacls $f /inheritance:r /grant '*S-1-5-32-544:F' '*S-1-5-18:F'
Disable-NetFirewallRule -Name OpenSSH-Server-In-TCP -ErrorAction SilentlyContinue
New-NetFirewallRule -Name caiwin-ssh -DisplayName 'caiwin SSH' -Direction Inbound -Protocol TCP -LocalPort 22 -RemoteAddress 192.168.110.6,192.168.110.254 -Action Allow -Profile Any
powercfg /change standby-timeout-ac 0
Get-Service sshd
Stop-Transcript
