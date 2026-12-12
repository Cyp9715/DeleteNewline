param([Parameter(Mandatory)][string]$App)
$ErrorActionPreference = 'Stop'
$utf8 = [Text.UTF8Encoding]::new($false)
$out = [IO.StreamWriter]::new((Join-Path $App 'ThirdPartyNotices.txt'),$false,$utf8)
try {
    $meta = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot enumerate dependencies' }
    $out.WriteLine('Delete Newline — third-party components')
    # Vendored artwork is outside Cargo's dependency graph. Check the pinned
    # upstream files before including their permission notice in both packages.
    $icons = Join-Path $PSScriptRoot '..\src\icons\lucide'
    $expected = @{
        'settings.svg' = 'C997A30359B065DEEA5B92F9113A74138E54D8DDA1E50075E3ED6E4A911375AA'
        'plus.svg' = 'DF164A89A79F6826BA89F8CA96FBB40257F3E15F5FFC2E2DD0F043B67B813C8D'
        'copy.svg' = '88A34AF8750D5C29101ADD697F9E814395B7A28CC796C63F0F1090BAF9C1327D'
        'LICENSE' = 'B495047BD93A9B06913511076F504DABA17D5BBEB3E0650F3BB53A4220329C57'
    }
    foreach ($file in $expected.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $icons $file) -Algorithm SHA256).Hash -ne $expected[$file]) {
            throw "Lucide asset changed. Verify the source and license for $file."
        }
    }
    $out.WriteLine()
    $out.WriteLine('----- Lucide 1.88.0 · settings.svg, plus.svg and copy.svg · ISC and MIT -----')
    $out.WriteLine('https://www.npmjs.com/package/lucide-static/v/1.88.0')
    $out.WriteLine([IO.File]::ReadAllText((Join-Path $icons 'LICENSE')))
    $out.WriteLine()
    $out.WriteLine('----- Microsoft Fluent UI · @fluentui/tokens 1.0.0-alpha.25 · MIT -----')
    $out.WriteLine('https://github.com/microsoft/fluentui/tree/6f67915833ad9ddcf03655133dd8d9c9f4806579/packages/tokens')
    $out.WriteLine([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'FluentTokens.LICENSE')))
    # GPUI Kit keeps its shared license at the root of the Git checkout.
    $kit = $meta.packages | Where-Object { $_.name -eq 'gpui-component' -and $_.source -like 'git+https://github.com/longbridge/gpui-kit*' }
    if ($kit) {
        $kitLicense = Join-Path (Split-Path $kit.manifest_path) '..\..\LICENSE-APACHE'
        $out.WriteLine()
        $out.WriteLine('----- GPUI Kit · Apache-2.0 -----')
        $out.WriteLine([IO.File]::ReadAllText($kitLicense))
    }
    foreach($crate in $meta.packages | Sort-Object name,version) {
        if (!$crate.source) { continue }
        $out.WriteLine("`r`n----- $($crate.name) $($crate.version) · $($crate.license) -----")
        if ($crate.repository) { $out.WriteLine($crate.repository) }
        $path = Split-Path $crate.manifest_path
        foreach ($f in Get-ChildItem -LiteralPath $path -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)([._-].*)?$' }) {
            $out.WriteLine([IO.File]::ReadAllText($f.FullName))
        }
    }
}
finally { $out.Dispose() }
