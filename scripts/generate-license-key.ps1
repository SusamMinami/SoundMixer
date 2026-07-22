param(
    [string]$OutputDirectory = '.tooling\license-keys'
)

$ErrorActionPreference = 'Stop'
$output = Join-Path (Get-Location) $OutputDirectory
New-Item -ItemType Directory -Force $output | Out-Null

$privatePem = Join-Path $output 'license-private.pem'
$privateDer = Join-Path $output 'license-private.pk8'
$publicDer = Join-Path $output 'license-public.der'

& openssl genpkey -algorithm ED25519 -out $privatePem
if ($LASTEXITCODE -ne 0) { throw 'Failed to generate Ed25519 private key.' }
& openssl pkcs8 -topk8 -nocrypt -in $privatePem -outform DER -out $privateDer
if ($LASTEXITCODE -ne 0) { throw 'Failed to export PKCS#8 private key.' }
& openssl pkey -in $privatePem -pubout -outform DER -out $publicDer
if ($LASTEXITCODE -ne 0) { throw 'Failed to export public key.' }

$privatePkcs8 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($privateDer)).
    TrimEnd('=').Replace('+', '-').Replace('/', '_')
$publicSpki = [IO.File]::ReadAllBytes($publicDer)
if ($publicSpki.Length -lt 32) { throw 'Unexpected Ed25519 public key format.' }
$rawPublic = $publicSpki[($publicSpki.Length - 32)..($publicSpki.Length - 1)]
$publicKey = [Convert]::ToBase64String($rawPublic).
    TrimEnd('=').Replace('+', '-').Replace('/', '_')

Write-Output "LICENSE_PRIVATE_KEY_PKCS8=$privatePkcs8"
Write-Output "TUNING_EXPERT_LICENSE_PUBLIC_KEY=$publicKey"
Write-Output "Private key files: $output"
