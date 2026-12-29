param([switch]$Test)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --release --locked -p stonenote-ffi --features floating-probe
    if ($LASTEXITCODE) { throw "Experimental Rust DLL build failed" }
    $dest = Join-Path (Get-Location) "out/FloatingBench"
    dotnet publish floating-bench/FloatingBench.csproj -c Release -o $dest
    if ($LASTEXITCODE) { throw "WinUI publish failed" }
    $exe = Join-Path $dest 'FloatingBench.exe'
    if ((Get-FileHash "$dest/stonenote_ffi.dll").Hash -ne (Get-FileHash 'target/release/stonenote_ffi.dll').Hash) {
        throw "Native DLL mismatch"
    }
    if ($Test) {
        $dir = New-Item -ItemType Directory -Path "target/floating-$([guid]::NewGuid())"
        $process = Start-Process -FilePath $exe -ArgumentList '--check' -WorkingDirectory $dir.FullName -WindowStyle Hidden -PassThru
        if (!$process.WaitForExit(30000)) { $process.Kill(); throw "Hidden check timed out. See $dir" }
        $log = Get-Content -Encoding UTF8 -LiteralPath "$dir/check.log"
        $log
        if ($process.ExitCode -or $log[-1] -ne 'PASS') { throw "Hidden check failed. See $dir" }
    }
    $exe
}
finally { Pop-Location }
