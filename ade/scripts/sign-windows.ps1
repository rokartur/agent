# Signs files with the Certum certificate RSCode's releases use, through ssign, and checks each signature.
# Usage: sign-windows.ps1 <file>... with CERTUM_EMAIL and CERTUM_OTP set
param([Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Files)
$ErrorActionPreference = 'Stop'
if (!$env:CERTUM_EMAIL -or !$env:CERTUM_OTP) { throw 'Missing Certum environment secrets' }
$Files = Get-Item -LiteralPath $Files | ForEach-Object FullName

$signer = Join-Path $env:RUNNER_TEMP 'ssign'
if (!(Test-Path $signer)) {
    Invoke-WebRequest https://github.com/Le-Syl21/ssign/releases/download/v0.1.12/ssign-windows-x86_64.zip -OutFile "$signer.zip"
    if ((Get-FileHash "$signer.zip").Hash -ne '3f0b435fc705d3ab9009633abb7ea08f8975decafcf36d704c0f0a12efc461e7') { throw 'Unexpected ssign archive' }
    Expand-Archive "$signer.zip" $signer
}

# ssign caches its signing session there; it goes with this step.
$env:XDG_RUNTIME_DIR = Join-Path $env:RUNNER_TEMP (New-Guid).ToString()
try {
    & "$signer/ssign.exe" --name Agent @Files
    if ($LASTEXITCODE -ne 0) { throw 'Signing failed' }
} finally {
    if (Test-Path $env:XDG_RUNTIME_DIR) { Remove-Item -Recurse -Force $env:XDG_RUNTIME_DIR }
}
foreach ($file in $Files) {
    $signature = Get-AuthenticodeSignature -LiteralPath $file
    if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate) {
        throw "Invalid or missing timestamped signature for $file ($($signature.Status))"
    }
    # SHA-256 of the public DER certificate. Update on renewal, in rokartur/rscode too.
    if ($signature.SignerCertificate.GetCertHashString([System.Security.Cryptography.HashAlgorithmName]::SHA256) -ne '90D130BA4B51EDDE66FDDC971B92D3D2A5563585CFB5352F2849CAB868F3F5A1') {
        throw "Unexpected signing certificate for $file"
    }
}
