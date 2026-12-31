# Build an isolated copy with a test entry point, leaving the production app and user data alone.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --release --locked -p stonenote-ffi
    if ($LASTEXITCODE) { throw 'Native build failed' }
    $source = New-Item -ItemType Directory -Force -Path out/toolbar-check-source
    $result = New-Item -ItemType Directory -Force -Path out/toolbar-check-bin
    Get-ChildItem -LiteralPath apps/windows -File |
        Where-Object { $_.Name -ne 'App.xaml.cs' } |
        Copy-Item -Destination $source.FullName -Force
    Copy-Item -LiteralPath scripts/ToolbarCheck.cs -Destination (Join-Path $source.FullName App.xaml.cs) -Force
    dotnet publish (Join-Path $source.FullName StoneNote.csproj) -o $result.FullName -c Release
    if ($LASTEXITCODE) { throw 'WinUI check build failed' }
    $log = Join-Path $result.FullName check.txt
    Set-Content -LiteralPath $log -Value 'WinUI toolbar checks'
    $app = Start-Process -FilePath (Join-Path $result.FullName StoneNote.exe) -WorkingDirectory $result.FullName -WindowStyle Hidden -PassThru
    if (!$app.WaitForExit(45000)) { $app.Kill(); throw 'WinUI check timed out' }
    Get-Content -LiteralPath $log
    if ($app.ExitCode -ne 0 -or (Get-Content -LiteralPath $log -Tail 1) -ne 'PASS') { throw 'WinUI check failed' }
}
finally { Pop-Location }
