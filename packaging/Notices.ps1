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
    $icons = Join-Path $PSScriptRoot '..\src\icons\phosphor'
    $expected = @{
        'gear-six.svg' = '2BB05EC80CC37505A3F21C74989DBB297AB8442A668F5FFBD6A8F7C1D5794C7B'
        'plus.svg' = 'D688FEB9DD2E41C1721D6906A05A2A42E18CD774762FE706D72B2BDFD91CDDC4'
        'copy.svg' = '5A892FC6A72866E60C67DB2088A87653CF44B57B1A5D183B36E950CDC5DD66B3'
        'LICENSE' = 'B5B1F1DA112D18EA2147DECFD48DDC1BF2B5AEB6C265381579340E95B15A2BB2'
    }
    foreach ($file in $expected.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $icons $file) -Algorithm SHA256).Hash -ne $expected[$file]) {
            throw "Phosphor asset changed. Verify the source and license for $file."
        }
    }
    $out.WriteLine()
    $out.WriteLine('----- Phosphor Icons 2.1.1 · Regular · gear-six.svg, plus.svg and copy.svg · MIT -----')
    $out.WriteLine('https://github.com/phosphor-icons/core/tree/2b75f3ad12b420c9504ef05df8d2564a28f8500e')
    $out.WriteLine([IO.File]::ReadAllText((Join-Path $icons 'LICENSE')))
    $out.WriteLine()
    $out.WriteLine('----- Microsoft Fluent UI · @fluentui/tokens 1.0.0-alpha.25 · MIT -----')
    $out.WriteLine('https://github.com/microsoft/fluentui/tree/6f67915833ad9ddcf03655133dd8d9c9f4806579/packages/tokens')
    $out.WriteLine([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'FluentTokens.LICENSE')))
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
