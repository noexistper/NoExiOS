
$ErrorActionPreference = "Stop"

# Project paths
$ProjectRoot = $PSScriptRoot
$KernelPath = Join-Path $ProjectRoot "kernel\noexi-kernel"
$KernelBuild = Join-Path $KernelPath "target\x86_64-unknown-none\release\noexi-kernel"
$BootKernel = Join-Path $ProjectRoot "boot\iso\boot\noexi.elf"
$IsoPath = Join-Path $ProjectRoot "boot\noexios.iso"
$IsoFolder = Join-Path $ProjectRoot "boot\iso"

Write-Host "`n==================================" -ForegroundColor Cyan
Write-Host "       NOEXIOS BUILD & RUN" -ForegroundColor Cyan
Write-Host "==================================" -ForegroundColor Cyan

# Step 1: Cargo check
Write-Host "`n[1/5] Checking kernel..." -ForegroundColor Yellow
Set-Location $KernelPath
cargo check

if ($LASTEXITCODE -ne 0) {
    throw "Cargo check failed."
}

# Step 2: Release build
Write-Host "`n[2/5] Building release kernel..." -ForegroundColor Yellow
cargo build --release

if ($LASTEXITCODE -ne 0) {
    throw "Release build failed."
}

# Verify release kernel
if (!(Test-Path $KernelBuild)) {
    throw "Release kernel ELF not found: $KernelBuild"
}

# Step 3: Copy kernel
Write-Host "`n[3/5] Copying kernel..." -ForegroundColor Yellow
Copy-Item $KernelBuild $BootKernel -Force

if (!(Test-Path $BootKernel)) {
    throw "Kernel copy failed."
}

# Step 4: Rebuild ISO
Write-Host "`n[4/5] Creating bootable ISO..." -ForegroundColor Yellow
Set-Location $ProjectRoot

xorriso -as mkisofs `
    -R -r -J `
    -V "NOEXIOS" `
    --efi-boot limine-uefi-cd.bin `
    -efi-boot-part `
    --efi-boot-image `
    --protective-msdos-label `
    -o ".\boot\noexios.iso" `
    ".\boot\iso"

if ($LASTEXITCODE -ne 0) {
    throw "ISO creation failed."
}

# Verify ISO
if (!(Test-Path $IsoPath)) {
    throw "ISO file was not created."
}

if ((Get-Item $IsoPath).Length -eq 0) {
    throw "ISO file is empty."
}

Write-Host "`nISO verified successfully." -ForegroundColor Green

# Step 5: Launch QEMU
Write-Host "`n[5/5] Launching NoExiOS in QEMU..." -ForegroundColor Green

qemu-system-x86_64 `
    -machine q35 `
    -m 4G `
    -drive if=pflash,format=raw,unit=0,readonly=on,file="C:\Program Files\qemu\share\edk2-x86_64-code.fd" `
    -drive if=pflash,format=raw,unit=1,file=".\boot\qemu\edk2-x86_64-vars.fd" `
    -cdrom $IsoPath `
    -boot menu=on `
    -serial stdio `
    -no-reboot `
    -no-shutdown

if ($LASTEXITCODE -ne 0) {
    Write-Host "QEMU exited with code $LASTEXITCODE" -ForegroundColor Red
}
else {
    Write-Host "`nQEMU session closed." -ForegroundColor Cyan
}
