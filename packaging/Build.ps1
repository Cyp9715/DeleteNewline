[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $PSScriptRoot '..\dist'),
    [string]$Wix = 'wix.exe',
    [string]$BuildRoot = (Join-Path $PSScriptRoot '..\stage'),
    [switch]$SkipTests
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$Destination = [IO.Path]::GetFullPath($Destination)
$BuildRoot = [IO.Path]::GetFullPath($BuildRoot)
$stage = Join-Path $BuildRoot ([Guid]::NewGuid().ToString('N').Substring(0,8))
$app = Join-Path $stage 'app'
$utf8 = [Text.UTF8Encoding]::new($false)
$progressPreference='SilentlyContinue'
function Check([string]$command) { if ($LASTEXITCODE -ne 0) { throw "$command failed ($LASTEXITCODE)" } }
function Esc([string]$value) { [Security.SecurityElement]::Escape($value) }
Push-Location $root
try {
    $version = ([xml](Get-Content 'Delete Newline/Delete Newline.csproj' -Raw)).Project.PropertyGroup.Version
    $base = "DeleteNewline-$version-x64"
    $cargo = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json)
    Check 'cargo metadata'
    if ($cargo.packages[0].version -ne $version) { throw 'Cargo version mismatch.' }
    $target = $cargo.target_directory
    $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$sdk) { throw 'Windows SDK MakeAppx is required.' }
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll" |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (!$crt) { throw 'Install the Visual C++ x64 redistributable files in Visual Studio.' }
    if (!$SkipTests) {
        dotnet test 'Delete Newline.Tests/Delete Newline.Tests.csproj' -c Release
        Check 'dotnet test'
        cargo test --release --locked
        Check 'cargo test'
    }
    cargo build --release --locked
    Check 'cargo build'
    New-Item -ItemType Directory -Force -Path $Destination,$app | Out-Null
    dotnet publish 'Delete Newline/Delete Newline.csproj' -c Release -r win-x64 --self-contained true -p:DebugType=None -o $app
    Check 'dotnet publish'
    Copy-Item -LiteralPath "$target\release\delete-newline-editor.exe",$crt.FullName,"$root\LICENSE" -Destination $app
    & "$PSScriptRoot\Notices.ps1" -App $app
    $wxs = @('<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Fragment><ComponentGroup Id="Payload">')
    $specs = @(
        @{Id='INSTALLFOLDER'; Guid='67C81FB5-6B29-43FC-88D9-1F3ADDC4B9E8'; Path=$app},
        @{Id='SKILLFOLDER'; Guid='CD622EEF-2A7F-44AC-933D-8BAA931910BF'; Path="$app\Skill"}
    )
    $counter = 0
    foreach ($part in $specs) {
        $id = $part.Id
        $wxs += '<Component Id="Files_{0}" Guid="{1}" Directory="{0}" Bitness="always64">' -f $id,$part.Guid
        $wxs += '<RegistryValue Root="HKCU" Key="Software\CypSoft\DeleteNewline\Installer" Name="{0}" Type="string" Value="{1}" KeyPath="yes" />' -f $id,$version
        $wxs += '<RemoveFolder Id="Remove_{0}" On="uninstall" />' -f $id
        foreach($item in Get-ChildItem -LiteralPath $part.Path -File | Sort-Object Name) {
            $counter++
            $fileId = if ($item.Name -eq 'DeleteNewline.exe') { 'HostExe' } else { "Payload$counter" }
            $wxs += '<File Id="{0}" Source="{1}" />' -f $fileId,(Esc $item.FullName)
        }
        $wxs += '</Component>'
    }
    if (@(Get-ChildItem -LiteralPath $app -Recurse -File).Count -ne $counter) {throw "Unexpected publish subdirectory. Update the MSI file list."}
    $wxs += '</ComponentGroup></Fragment></Wix>'
    [IO.File]::WriteAllLines("$stage\Payload.wxs", [string[]]$wxs, $utf8)
    & $Wix build "$PSScriptRoot\Installer.wxs" "$stage\Payload.wxs" -arch x64 -d "Version=$version" -d "AppIcon=$root\Delete Newline\Assets\favicon_64x64.ico" -pdbtype none -o "$Destination\$base.msi"
    Check 'WiX'
    $store = "$stage\store"
    Copy-Item -LiteralPath $app -Destination $store -Recurse
    New-Item -ItemType Directory -Path "$store\Assets" | Out-Null
    Copy-Item -LiteralPath 'Delete Newline\Package.appxmanifest' -Destination "$store\AppxManifest.xml"
    foreach($asset in Get-ChildItem 'Delete Newline\Assets\*.scale-100.png'){
        Copy-Item -LiteralPath $asset.FullName -Destination (Join-Path "$store\Assets" $asset.Name.Replace('.scale-100',''))
    }
    & $sdk.FullName pack /o /d $store /p "$Destination\$base-Store-unsigned.msix"
    Check 'MakeAppx'
    Write-Output "Published $base from $stage"
}
finally { Pop-Location }
