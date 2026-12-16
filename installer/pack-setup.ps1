param(
    [Parameter(Mandatory=$true)][string]$StubExe,
    [Parameter(Mandatory=$true)][string]$ManifestJson,
    [Parameter(Mandatory=$true)][string]$PayloadZip,
    [Parameter(Mandatory=$true)][string]$OutExe
)
$ErrorActionPreference = "Stop"
$stubBytes = [System.IO.File]::ReadAllBytes($StubExe)
$manBytes = [System.IO.File]::ReadAllBytes($ManifestJson)
$zipBytes = [System.IO.File]::ReadAllBytes($PayloadZip)
$mLen = [System.BitConverter]::GetBytes([uint32]$manBytes.Length)
$zLen = [System.BitConverter]::GetBytes([uint64]$zipBytes.Length)
$magic = [System.Text.Encoding]::ASCII.GetBytes("FMSETUP1")

$outDir = Split-Path -Parent $OutExe
if ($outDir) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
$fs = [System.IO.File]::Create($OutExe)
try {
    $fs.Write($stubBytes, 0, $stubBytes.Length)
    $fs.Write($manBytes, 0, $manBytes.Length)
    $fs.Write($zipBytes, 0, $zipBytes.Length)
    $fs.Write($mLen, 0, 4)
    $fs.Write($zLen, 0, 8)
    $fs.Write($magic, 0, 8)
} finally {
    $fs.Dispose()
}
$hash = (Get-FileHash $OutExe -Algorithm SHA256).Hash
Set-Content -Path "$OutExe.sha256" -Value "$hash  $(Split-Path -Leaf $OutExe)" -NoNewline
Write-Host "Built setup: $OutExe ($([math]::Round((Get-Item $OutExe).Length/1MB,2)) MB) SHA256=$hash"
