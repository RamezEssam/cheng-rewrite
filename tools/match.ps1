<#
.SYNOPSIS
    Plays a match between two UCI engines with fastchess, to measure strength.

.DESCRIPTION
    Every opening is played twice with colors swapped. Expects fastchess.exe in
    tools\bin, or somewhere on the PATH.

    Two ways to use it:
      - A fixed number of games, to estimate the rating difference.
      - With -Sprt, as many games as it takes to accept or reject a change.

.EXAMPLE
    tools\match.ps1 -Old tools\bin\before.exe -Sprt
    Is the current code better than the saved build?

.EXAMPLE
    tools\match.ps1 -Old F:\cheng\target\release\cheng.exe -OldHash 0 -Games 200
    How much stronger is it than the original engine, which has no Hash option?
#>
param(
    [Parameter(Mandatory)][string]$Old,
    # Left out, the current code is built and used
    [string]$New,
    [int]$Games = 200,
    # Seconds for the game + seconds per move
    [string]$Time = '8+0.08',
    # Keep this below the number of real cores, or the engines disturb each other
    [int]$Concurrency = 6,
    # Megabytes, or 0 for an engine without a Hash option
    [int]$NewHash = 16,
    [int]$OldHash = 16,
    [switch]$Sprt,
    # With -Sprt: a change worth $Elo1 is accepted, one worth $Elo0 rejected
    [double]$Elo0 = 0,
    [double]$Elo1 = 5
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$bin = Join-Path $PSScriptRoot 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null

$fastchess = Join-Path $bin 'fastchess.exe'
if (-not (Test-Path $fastchess)) {
    $command = Get-Command fastchess -ErrorAction SilentlyContinue
    if (-not $command) {
        throw "fastchess.exe not found. Put it in $bin. It's at https://github.com/Disservin/fastchess/releases"
    }
    $fastchess = $command.Source
}

if (-not $New) {
    cargo build --release --manifest-path (Join-Path $root 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
    # a copy, so that building again during the match is safe
    $New = Join-Path $bin 'current.exe'
    Copy-Item (Join-Path $root 'target\release\cheng.exe') $New -Force
}
$New = (Resolve-Path $New).Path
$Old = (Resolve-Path $Old).Path

$arguments = @('-engine', "cmd=$New", 'name=new')
if ($NewHash -gt 0) { $arguments += "option.Hash=$NewHash" }
$arguments += @('-engine', "cmd=$Old", 'name=old')
if ($OldHash -gt 0) { $arguments += "option.Hash=$OldHash" }

# an SPRT stops by itself, so this is only an upper limit
$rounds = if ($Sprt) { 20000 } else { [math]::Ceiling($Games / 2) }
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$arguments += @(
    '-each', "tc=$Time"
    '-rounds', $rounds, '-games', 2, '-repeat'
    '-concurrency', $Concurrency
    '-openings', "file=$(Join-Path $PSScriptRoot 'openings.epd')", 'format=epd', 'order=random'
    '-pgnout', "file=$(Join-Path $bin "match-$stamp.pgn")"
    # a crash loses the game, but not the match
    '-recover'
    '-ratinginterval', 10
    # fastchess saves its state here, instead of in the current folder
    '-config', "outname=$(Join-Path $bin 'config.json')"
)
if ($Sprt) {
    $arguments += @('-sprt', "elo0=$Elo0", "elo1=$Elo1", 'alpha=0.05', 'beta=0.05')
}

& $fastchess @arguments
exit $LASTEXITCODE
