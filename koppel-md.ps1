# Registreert md-view als "Markdown-viewer" voor .md en .markdown (alleen voor de huidige gebruiker, HKCU).
# Daarna kies je hem zelf als standaard: rechtsklik op een .md-bestand > Openen met > Andere app kiezen
# > Markdown-viewer > Altijd. Windows laat een programma de standaard-app niet zelf instellen.
#
# Ongedaan maken:  .\koppel-md.ps1 -Verwijder

param(
    [string]$Exe = "C:\git\sftp-mount\target\md-view-test\release\md-view.exe",
    [switch]$Verwijder
)

$progId  = "MdView.Markdown"
$classes = "HKCU:\Software\Classes"

if ($Verwijder) {
    Remove-Item "$classes\$progId" -Recurse -ErrorAction SilentlyContinue
    Remove-Item "$classes\Applications\md-view.exe" -Recurse -ErrorAction SilentlyContinue
    foreach ($ext in ".md", ".markdown") {
        Remove-ItemProperty "$classes\$ext\OpenWithProgids" -Name $progId -ErrorAction SilentlyContinue
    }
    Write-Host "md-view-koppeling verwijderd."
    return
}

if (-not (Test-Path $Exe)) { throw "md-view.exe niet gevonden: $Exe" }
$cmd = "`"$Exe`" `"%1`""

# New-Item -Force zou een bestaande sleutel leegmaken; daarom alleen aanmaken als hij ontbreekt.
function Initialize-Key([string]$Path) { if (-not (Test-Path $Path)) { New-Item $Path -Force | Out-Null } }

# ProgId
Initialize-Key "$classes\$progId\shell\open\command"
Set-ItemProperty "$classes\$progId" -Name "(default)" -Value "Markdown-document"
Set-ItemProperty "$classes\$progId" -Name "FriendlyTypeName" -Value "Markdown-document"
Initialize-Key "$classes\$progId\DefaultIcon"
Set-ItemProperty "$classes\$progId\DefaultIcon" -Name "(default)" -Value "`"$Exe`",0"
Set-ItemProperty "$classes\$progId\shell\open\command" -Name "(default)" -Value $cmd

# Naam zoals die in "Openen met" verschijnt
Initialize-Key "$classes\Applications\md-view.exe\shell\open\command"
Set-ItemProperty "$classes\Applications\md-view.exe" -Name "FriendlyAppName" -Value "Markdown-viewer"
Set-ItemProperty "$classes\Applications\md-view.exe\shell\open\command" -Name "(default)" -Value $cmd
Initialize-Key "$classes\Applications\md-view.exe\SupportedTypes"
foreach ($ext in ".md", ".markdown") {
    Set-ItemProperty "$classes\Applications\md-view.exe\SupportedTypes" -Name $ext -Value ""
    Initialize-Key "$classes\$ext\OpenWithProgids"
    Set-ItemProperty "$classes\$ext\OpenWithProgids" -Name $progId -Value ""
}

Write-Host "Klaar. Kies nu: rechtsklik op een .md-bestand > Openen met > Andere app kiezen > Markdown-viewer > Altijd."
