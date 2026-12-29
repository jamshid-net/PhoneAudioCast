# Installs silently in each language, runs the app, uninstalls, and checks what
# is left. Fails on the first problem.
param([Parameter(Mandatory)][string]$Setup, [string]$Arch = 'x86_64')
$ErrorActionPreference = 'Stop'
$dir = Join-Path ([IO.Path]::GetTempPath()) 'PhoneAudioCast smoke test'
$exe = "$dir\PhoneAudioCast.exe"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$key = 'HKCU:\Software\PhoneAudioCast'

function Check($ok, $what) { if (-not $ok) { throw "FAILED: $what" }; "  ok: $what" }
function Start-And-Wait($file, $arguments, $seconds = 60) {
    $p = Start-Process $file -ArgumentList $arguments -PassThru
    $null = $p.Handle  # keeps ExitCode available
    if (-not $p.WaitForExit($seconds * 1000)) { $p.Kill(); throw "FAILED: $file $arguments did not finish" }
    $p.ExitCode
}
function RunValue { (Get-ItemProperty $run -ErrorAction SilentlyContinue).PhoneAudioCast }

foreach ($lang in 'uz', 'ru', 'en') {
    "== $lang"
    $tasks = if ($lang -eq 'en') { '' } else { 'autostart' }
    $code = Start-And-Wait $Setup "/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /LANG=$lang /TASKS=`"$tasks`" /DIR=`"$dir`""
    Check ($code -eq 0) 'setup succeeds, also over a running copy'
    Check ((Get-ItemProperty $key).Language -eq $lang) 'the chosen language is stored for the app'
    if ($tasks) { Check ((RunValue) -match '^".*\\PhoneAudioCast smoke test\\PhoneAudioCast\.exe"$') 'autostart is on' } else { Check (-not (RunValue)) 'autostart is off' }

    $out = Join-Path ([IO.Path]::GetTempPath()) 'pac-self-test.txt'
    $p = Start-Process $exe -ArgumentList '--self-test' -RedirectStandardOutput $out -PassThru
    $null = $p.Handle
    Check ($p.WaitForExit(20000) -and $p.ExitCode -eq 0) 'the exe starts'
    $text = Get-Content $out -Encoding UTF8
    $text | ForEach-Object { "      $_" }
    Check ($text -match " $Arch$") "native $Arch exe is installed"
    Check ($text -contains "language: $lang") 'the app uses the chosen language'

    # Stays running: the next round installs over it.
    $app = Start-Process $exe -PassThru
    Start-Sleep 3
    if (($text -match 'API: present')) { Check (-not $app.HasExited) 'the app keeps running' } else { "  skipped: no Bluetooth audio API here" ; if (-not $app.HasExited) { $app.Kill() } }
}
$code = Start-And-Wait "$dir\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES'
Start-Sleep 3  # the uninstaller finishes from a temporary copy
Check ($code -eq 0) 'uninstall succeeds'
Check ($app.HasExited) 'the running app was closed'
Check (-not (Test-Path $exe)) 'the exe is gone'
Check (-not (Test-Path $key)) 'the registry key is gone'
Check (-not (RunValue)) 'the autostart entry is gone'
Check (-not (Test-Path "$env:APPDATA\PhoneAudioCast")) 'the settings are gone'
'ALL OK'
