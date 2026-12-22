# Builds Lumen for Windows with VLC and mpv next to it: an installer and a portable zip, into dist\.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Set-Location (Join-Path $PSScriptRoot '..\..')

$vlc = '3.0.24'
$downloads = @(
  @{ File = "vlc-$vlc-win64.zip"; Url = "https://get.videolan.org/vlc/$vlc/win64/vlc-$vlc-win64.zip"
     Hash = 'fcf30850371ad10c9373cc4f0f4501e7dee49e3e9ae9f20c72fb2661a1ca6323' },
  @{ File = 'mpv-dev.7z'; Url = 'https://downloads.sourceforge.net/project/mpv-player-windows/libmpv/mpv-dev-x86_64-20261108-git-55d3feb45c.7z'
     Hash = '7c147cb7ceaba717414e782ef4398de728f679db6e86daaa8aeb175670cb7994' }
)
$version = if ($env:VERSION) { $env:VERSION } else { (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches.Groups[1].Value }

cargo build --release --locked
if ($LASTEXITCODE) { throw 'The build failed' }

New-Item -ItemType Directory -Force vendor, dist | Out-Null
foreach ($d in $downloads) {
  $path = "vendor\$($d.File)"
  if (-not (Test-Path $path)) { curl.exe -fL --retry 3 -o $path $d.Url; if ($LASTEXITCODE) { throw "Could not download $($d.Url)" } }
  $hash = (Get-FileHash $path -Algorithm SHA256).Hash
  if ($hash -ne $d.Hash) { throw "$path is not the file it should be ($hash)" }
}

$app = 'dist\Lumen'
if (Test-Path $app) { Remove-Item -Recurse -Force $app }
New-Item -ItemType Directory -Force "$app\vlc" | Out-Null
Copy-Item target\release\lumen.exe "$app\Lumen.exe"
Copy-Item LICENSE "$app\LICENSE.txt"

if (-not (Test-Path "vendor\vlc-$vlc")) { Expand-Archive "vendor\vlc-$vlc-win64.zip" vendor }
Copy-Item "vendor\vlc-$vlc\libvlc.dll", "vendor\vlc-$vlc\libvlccore.dll" "$app\vlc"
Copy-Item -Recurse "vendor\vlc-$vlc\plugins" "$app\vlc\plugins"
# Lumen draws its own window, so VLC's windows are only weight.
Remove-Item -Recurse -Force "$app\vlc\plugins\gui", "$app\vlc\plugins\lua" -ErrorAction SilentlyContinue

7z x -y -ovendor\mpv vendor\mpv-dev.7z | Out-Null
if ($LASTEXITCODE) { throw 'Could not unpack mpv' }
Copy-Item vendor\mpv\libmpv-2.dll $app

Compress-Archive -Force $app "dist\Lumen-$version-windows-x64-portable.zip"

$iscc = Get-Command iscc -ErrorAction SilentlyContinue
$iscc = if ($iscc) { $iscc.Source } else { "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
if (Test-Path $iscc) {
  & $iscc /Qp "/DVersion=$version" packaging\windows\lumen.iss
  if ($LASTEXITCODE) { throw 'The installer was not built' }
} else {
  Write-Warning 'Inno Setup is not installed, so there is no installer. The portable zip is ready.'
}
Get-ChildItem dist | Format-Table Name, Length
