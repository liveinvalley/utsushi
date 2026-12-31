# Installs NVIDIA's driver for graphics (GRID), which AWS offers for its instances:
# https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/nvidia-GRID-driver.html
# By that page, installing it accepts the NVIDIA GRID Cloud EULA.
#
# Only the driver itself: NVIDIA's installer ended with 0xE0E00064 here, and shows its
# errors in a window that nobody sees. C: needs about 7 GB free; 30 GB in all are too few.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$url = 'https://ec2-windows-nvidia-drivers.s3.amazonaws.com/grid-19.7/582.99_grid_win10_win11_server2022_server2025_dch_64bit_international_aws_swl.exe'
$folder = 'C:\setup\nvidia'
New-Item -ItemType Directory -Force $folder | Out-Null
Invoke-WebRequest $url -OutFile "$folder\nvidia.exe" -UseBasicParsing
$signature = Get-AuthenticodeSignature "$folder\nvidia.exe"
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'NVIDIA') { throw 'the driver is not signed by NVIDIA' }
tar.exe -xf "$folder\nvidia.exe" -C $folder Display.Driver
if ($LASTEXITCODE -ne 0) { throw "tar: $LASTEXITCODE" }
pnputil.exe /add-driver "$folder\Display.Driver\nvgridsw_aws.inf" /install
$code = $LASTEXITCODE
Remove-Item $folder -Recurse -Force
"pnputil: $code"
# 3010: done, a restart is needed.
if ($code -notin 0, 3010) { exit 1 }
exit 0
