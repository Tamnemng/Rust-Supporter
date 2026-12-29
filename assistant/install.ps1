<#
.SYNOPSIS
  Cài hoặc gỡ trợ lý DeskDive cho tài khoản Windows đang dùng. Không cần quyền quản trị.
.EXAMPLE
  .\install.ps1                 cài, hỏi vài câu, ghép điện thoại, chạy
  .\install.ps1 -Autostart      như trên và tự chạy khi đăng nhập Windows
  .\install.ps1 -WhatIf         chỉ nói sẽ làm gì, không đổi gì
  .\install.ps1 -Uninstall      gỡ chương trình, giữ dữ liệu
  .\install.ps1 -Uninstall -RemoveData   gỡ cả cấu hình, lịch sử và khoá ghép điện thoại
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [string]$Source,
    [switch]$Autostart,
    [switch]$Uninstall,
    [switch]$RemoveData
)
$ErrorActionPreference = 'Stop'

$Name = 'deskdive-assistant.exe'
$Dir = Join-Path $env:LOCALAPPDATA 'Programs\DeskDiveAssistant'
$Exe = Join-Path $Dir $Name
$Data = Join-Path $env:LOCALAPPDATA 'deskdive-assistant'
$Run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Invoke-Assistant([string[]]$Words) {
    & $Exe @Words
    if ($LASTEXITCODE -ne 0) { throw "Lệnh '$Words' không xong. Sửa điều vừa báo rồi chạy lại install.ps1." }
}

# Only the copy installed here: another one on this computer is somebody's own business.
function Get-Running {
    @(Get-Process -Name 'deskdive-assistant' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe })
}

function Stop-Installed {
    if (-not (Get-Running)) { return }
    if (-not $PSCmdlet.ShouldProcess($Exe, 'Dừng trợ lý đang chạy')) { return }
    Invoke-Assistant 'stop'
    foreach ($i in 1..30) {
        if (-not (Get-Running)) { return }
        Start-Sleep -Seconds 1
    }
    throw 'Trợ lý chưa dừng sau 30 giây. Đợi việc đang làm xong rồi chạy lại.'
}

if ($RemoveData -and -not $Uninstall) { throw '-RemoveData chỉ dùng cùng -Uninstall.' }

function Deny([string]$Text) {
    if ($WhatIfPreference) { Write-Warning $Text } else { throw $Text }
}
$other = @(Get-Process -Name 'deskdive-assistant' -ErrorAction SilentlyContinue | Where-Object { $_.Path -ne $Exe })

if ($Uninstall) {
    # A copy that runs from elsewhere uses the same data.
    if ($RemoveData -and $other) { Deny "Còn một bản trợ lý khác đang chạy và dùng chung dữ liệu ở $Data. Dừng nó trước đã, chưa gỡ gì." }
    Stop-Installed
    $auto = (Get-ItemProperty -Path $Run -Name 'DeskDiveAssistant' -ErrorAction SilentlyContinue).DeskDiveAssistant
    if ($auto -and $auto.StartsWith("`"$Exe`"", 'OrdinalIgnoreCase')) {
        if ($PSCmdlet.ShouldProcess('DeskDiveAssistant', 'Bỏ tự chạy khi đăng nhập')) {
            Remove-ItemProperty -Path $Run -Name 'DeskDiveAssistant'
        }
    }
    # Only what was put here: a config.toml beside the program is the owner's.
    foreach ($file in @($Exe, (Join-Path $Dir 'deskdive.exe')) | Where-Object { Test-Path -LiteralPath $_ }) {
        if ($PSCmdlet.ShouldProcess($file, 'Xoá chương trình')) { Remove-Item -LiteralPath $file -Force }
    }
    if ((Test-Path -LiteralPath $Dir) -and -not $WhatIfPreference) {
        if (Get-ChildItem -LiteralPath $Dir -Force) { Write-Host "Giữ lại những file khác trong $Dir" }
        else { Remove-Item -LiteralPath $Dir -Force }
    }
    if ($RemoveData) {
        if (Test-Path -LiteralPath $Data) {
            # Without its signing key the phone app can never be updated again.
            $keys = @(Get-ChildItem -LiteralPath $Data -Filter '*.jks' -File)
            foreach ($item in Get-ChildItem -LiteralPath $Data -Force | Where-Object { $keys.FullName -notcontains $_.FullName }) {
                if ($PSCmdlet.ShouldProcess($item.FullName, 'Xoá dữ liệu')) { Remove-Item -LiteralPath $item.FullName -Recurse -Force }
            }
            if ($keys) { Write-Host "Giữ lại khoá ký app điện thoại: $($keys.FullName -join ', ')" }
            elseif ($PSCmdlet.ShouldProcess($Data, 'Xoá thư mục dữ liệu')) { Remove-Item -LiteralPath $Data -Recurse -Force }
        }
        if ($PSCmdlet.ShouldProcess('phone.deskdive-assistant', 'Xoá khoá ghép điện thoại')) {
            & cmdkey.exe '/delete:phone.deskdive-assistant' | Out-Null
        }
    }
    elseif (Test-Path -LiteralPath $Data) {
        Write-Host "Dữ liệu và cấu hình còn ở $Data. Muốn xoá cả: install.ps1 -Uninstall -RemoveData"
    }
    return
}

if (-not $Source) {
    $Source = @((Join-Path $PSScriptRoot $Name), (Join-Path $PSScriptRoot "target\release\$Name")) |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $Source) { throw "Không thấy $Name cạnh file này. Chép nó vào đây, hoặc build trước: cargo build --release" }
}
elseif (-not (Test-Path -LiteralPath $Source -PathType Leaf)) { throw "Không thấy $Source" }
else { $Source = (Resolve-Path -LiteralPath $Source).ProviderPath }

if ($other) { Deny "Một bản trợ lý khác đang chạy: $($other[0].Path). Dừng nó trước (lệnh stop), vì hai bản không chạy cùng lúc được." }

Stop-Installed
if ($PSCmdlet.ShouldProcess($Exe, "Chép $Source")) {
    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    Copy-Item -LiteralPath $Source -Destination $Exe -Force
}
# DeskDive itself controls the screen. The assistant works without it.
$desk = @((Join-Path (Split-Path $Source) 'deskdive.exe'), (Join-Path $PSScriptRoot '..\target\release\deskdive.exe')) |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if ($desk -and $PSCmdlet.ShouldProcess((Join-Path $Dir 'deskdive.exe'), "Chép $desk")) {
    Copy-Item -LiteralPath $desk -Destination $Dir -Force
}

if (Test-Path -LiteralPath (Join-Path $Data 'config.toml')) {
    Write-Host "Dùng tiếp cấu hình ở $Data. Muốn làm lại: `"$Exe`" setup"
}
elseif ($PSCmdlet.ShouldProcess($Data, 'Hỏi vài câu và tạo cấu hình (setup)')) { Invoke-Assistant 'setup' }
if ($PSCmdlet.ShouldProcess('điện thoại', 'Hiện mã QR để ghép (pair)')) {
    Invoke-Assistant 'pair'
    Read-Host 'Quét mã xong thì bấm Enter' | Out-Null
}
if ($PSCmdlet.ShouldProcess($Exe, 'Chạy nền (start)')) { Invoke-Assistant 'start' }
if ($Autostart -and $PSCmdlet.ShouldProcess($Exe, 'Tự chạy khi đăng nhập Windows (autostart on)')) { Invoke-Assistant 'autostart', 'on' }
if (-not $WhatIfPreference) {
    Write-Host "Xong. Xem máy còn thiếu gì: `"$Exe`" doctor"
    if (-not $Autostart) { Write-Host "Muốn tự chạy khi đăng nhập: `"$Exe`" autostart on" }
}
