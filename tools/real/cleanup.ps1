# Gỡ các mục BCD do boot-once.ps1 thêm và file đánh dấu.
$dir = 'D:\CaiWin.tmp'
foreach ($id in (Get-Content "$dir\bcd-ids.txt") -split ' ') { bcdedit /delete $id }
Remove-Item "$dir\bcd-ids.txt", 'D:\caiwin-stage.id' -ErrorAction SilentlyContinue
