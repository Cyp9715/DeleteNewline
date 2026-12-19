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
    $cargo = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json)
    Check 'cargo metadata'
    $version = ($cargo.packages | Where-Object name -eq 'delete-newline-host').version
    $base = "DeleteNewline-$version-x64"
    $manifest = ([xml](Get-Content 'Delete Newline/Package.appxmanifest' -Raw)).Package
    if (!$version -or ($cargo.packages | Where-Object version -ne $version) -or $manifest.Identity.Version -ne "$version.0") {
        throw 'Host, GPUI editor and Store versions must agree.'
    }
    $target = $cargo.target_directory
    $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
        Where-Object { Test-Path -LiteralPath (Join-Path $_.DirectoryName 'makepri.exe') } |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$sdk) { throw 'The Windows SDK with MakeAppx and MakePri is required.' }
    $makePri = Join-Path $sdk.DirectoryName 'makepri.exe'
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll" |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (!$crt) { throw 'Install the Visual C++ x64 redistributable files in Visual Studio.' }
    if (!$SkipTests) {
        cargo test --workspace --release --locked
        Check 'cargo test'
    }
    cargo build --workspace --release --locked
    Check 'cargo build'
    New-Item -ItemType Directory -Force -Path $Destination,$app | Out-Null
    Copy-Item -LiteralPath "$target\release\DeleteNewline.exe","$target\release\delete-newline-editor.exe",$crt.FullName,"$root\LICENSE" -Destination $app
    New-Item -ItemType Directory -Path "$app\Skill" | Out-Null
    Copy-Item -LiteralPath "$root\skill\DeleteNewline\SKILL.md","$root\skill\DeleteNewline\Invoke-DeleteNewline.ps1" -Destination "$app\Skill"
    foreach ($exe in Get-ChildItem "$app\*.exe") {
        if ($exe.VersionInfo.ProductVersion -ne $version) { throw "Version mismatch in $($exe.Name)" }
    }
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
    # Windows needs indexed target sizes and both unplated forms to show the
    # taskbar icon without a system-colored background in light and dark mode.
    Copy-Item -Path 'Delete Newline\Assets\Square44x44Logo.*targetsize-*.png' -Destination "$store\Assets"
    $config = "$stage\priconfig.xml"
    & $makePri createconfig /cf $config /dq en-US /pv 10.0.0
    Check 'MakePri createconfig'
    # This is a standalone MSIX. Keep all candidates in a single resource map.
    $priConfig = [xml](Get-Content -LiteralPath $config -Raw)
    [void]$priConfig.resources.RemoveChild($priConfig.resources.packaging)
    $priConfig.Save($config)
    & $makePri new /pr $store /cf $config /of "$stage\resources.pri"
    Check 'MakePri new'
    Copy-Item -LiteralPath "$stage\resources.pri" -Destination $store
    & $sdk.FullName pack /o /d $store /p "$Destination\$base-Store-unsigned.msix"
    Check 'MakeAppx'
    Write-Output "Published $base from $stage"
}
finally { Pop-Location }
