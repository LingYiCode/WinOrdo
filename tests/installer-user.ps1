# Disposable GitHub Windows packaging VM only. Never create an account on a developer's machine.
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -ne 'LingYiCode/WinOrdo' -or
    !($env:GITHUB_EVENT_NAME -eq 'workflow_dispatch' -or ($env:GITHUB_EVENT_NAME -eq 'push' -and $env:GITHUB_REF_TYPE -eq 'tag'))) {
    throw 'Standard-user setup tests require a GitHub-hosted Windows packaging run in LingYiCode/WinOrdo.'
}

# Run the entire lifecycle under one logon so HKCU and the profile belong to the new user.
$probe = {
    param($ExpectedSid, $SetupHash, $ExeHash)
    $ErrorActionPreference = 'Stop'
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    if ($identity.User.Value -ne $ExpectedSid -or $identity.Groups.Value -contains 'S-1-5-32-544') {
        throw 'Expected the temporary standard user.'
    }
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if ($local -ne "$env:USERPROFILE\AppData\Local" -or (Split-Path $env:USERPROFILE -Leaf) -ne $identity.Name.Split('\')[-1]) {
        throw 'The standard user profile was not loaded.'
    }
    $setup = Join-Path $PSScriptRoot 'setup.exe'
    if ((Get-FileHash -LiteralPath $setup).Hash -ne $SetupHash) { throw 'Unexpected setup binary.' }
    $app = Join-Path $local 'Programs\WinOrdo'
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{3C249CD0-DE13-4B8C-97B1-894A78BD51E5}_is1'
    $silent = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/SP-', '/NORESTART', '/NOICONS')
    $blocked = Join-Path $env:ProgramFiles "WinOrdo-$env:USERNAME"
    $log = Join-Path $local 'blocked-setup.log'
    if ((Test-Path -LiteralPath $blocked) -or (Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $key)) {
        throw 'Expected a clean profile and target.'
    }
    $options = $silent + @(('/DIR="' + $blocked + '"'), ('/LOG="' + $log + '"'))
    $result = Start-Process $setup -ArgumentList $options -Wait -PassThru
    if ($result.ExitCode -eq 0 -or (Test-Path -LiteralPath $blocked) -or (Test-Path -LiteralPath $app) -or
        !(Select-String -LiteralPath $log -SimpleMatch "Cannot write to installation directory: $blocked" -Quiet)) {
        throw 'Setup did not reject the protected destination before installation.'
    }

    # The root is writable, but a file occupies the required notices directory.
    [IO.Directory]::CreateDirectory($app) | Out-Null
    $notices = Join-Path $app 'notices'
    [IO.File]::WriteAllText($notices, 'keep')
    $original = (Get-FileHash -LiteralPath $notices).Hash
    $log = Join-Path $local 'notices-setup.log'
    $result = Start-Process $setup -ArgumentList ($silent + ('/LOG="' + $log + '"')) -Wait -PassThru
    if ($result.ExitCode -eq 0 -or (Test-Path -LiteralPath $key) -or
        @(Get-ChildItem -LiteralPath $app -Force).Count -ne 1 -or (Get-FileHash -LiteralPath $notices).Hash -ne $original -or
        !(Select-String -LiteralPath $log -SimpleMatch "Cannot write to installation directory: $notices" -Quiet)) {
        throw 'Setup did not reject the notices conflict cleanly before installation.'
    }
    Remove-Item -LiteralPath $notices
    [IO.Directory]::Delete($app)

    $marker = Join-Path $app 'winordo-data\test.txt'
    foreach ($pass in 1, 2) {
        $result = Start-Process $setup -ArgumentList $silent -Wait -PassThru
        if ($result.ExitCode -ne 0) { throw "Default setup pass $pass failed ($($result.ExitCode))." }
        $location = Get-ItemPropertyValue -LiteralPath $key -Name InstallLocation
        if ($location.TrimEnd('\') -ne $app -or (Get-FileHash -LiteralPath "$app\WinOrdo.exe").Hash -ne $ExeHash) {
            throw 'Wrong HKCU registration, default directory or installed executable.'
        }
        if ($pass -eq 1) {
            New-Item -ItemType Directory -Path "$app\winordo-data" -Force | Out-Null
            [IO.File]::WriteAllText($marker, 'keep')
            Remove-Item -LiteralPath "$app\README.txt"
        } elseif (!(Test-Path -LiteralPath "$app\README.txt") -or [IO.File]::ReadAllText($marker) -cne 'keep') {
            throw 'Upgrade did not restore the payload or changed user data.'
        }
    }
    $result = Start-Process "$app\unins000.exe" -ArgumentList $silent -Wait -PassThru
    if ($result.ExitCode -ne 0 -or (Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath "$app\WinOrdo.exe") -or
        [IO.File]::ReadAllText($marker) -cne 'keep') { throw 'Per-user uninstall or data retention failed.' }
}

$setup = (Resolve-Path 'target\packages\WinOrdo-*-setup-x64.exe').Path
$exe = (Resolve-Path 'target\x86_64-pc-windows-msvc\release\winordo.exe').Path
$sdk = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin'
$mt = Get-ChildItem "$sdk\*\x64\mt.exe" -File | Sort-Object FullName -Descending | Select-Object -First 1
if (!$mt -or $setup -isnot [string]) { throw 'Expected the Windows SDK and exactly one setup package.' }

$name = 'wo' + [guid]::NewGuid().ToString('N').Substring(0, 14)
$password = [Security.SecureString]::new()
$account = $null
# The new user needs read access to the package, not the runner's profile or workspace.
$stage = New-Item -ItemType Directory -Path "$env:ProgramData\$name"
try {
    foreach ($binary in $setup, $exe) {
        $manifest = Join-Path $stage "$([IO.Path]::GetFileName($binary)).manifest"
        & $mt.FullName -nologo "-inputresource:$binary;#1" "-out:$manifest"
        if ($LASTEXITCODE -ne 0) { throw "Cannot extract manifest from $binary." }
        $xml = [xml](Get-Content -LiteralPath $manifest -Raw)
        $level = $xml.assembly.trustInfo.security.requestedPrivileges.requestedExecutionLevel
        if ($level.level -cne 'asInvoker' -or $level.uiAccess -cne 'false') { throw "Unexpected execution level for $binary." }
    }
    Copy-Item -LiteralPath $setup -Destination "$stage\setup.exe"
    Set-Content -LiteralPath "$stage\check.ps1" -Value $probe.ToString()
    foreach ($char in 'Aa1!'.ToCharArray()) { $password.AppendChar($char) }
    for ($i = 0; $i -lt 28; $i++) {
        $password.AppendChar([char][Security.Cryptography.RandomNumberGenerator]::GetInt32(33, 127))
    }
    $account = New-LocalUser -Name $name -Password $password
    # Leave the environment unset so Windows builds it from this profile, not the CI job.
    $start = [Diagnostics.ProcessStartInfo]::new("$PSHOME\pwsh.exe")
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.LoadUserProfile = $true
    $start.Domain = $env:COMPUTERNAME
    $start.UserName = $name
    $start.Password = $password
    $start.WorkingDirectory = $stage.FullName
    $start.RedirectStandardError = $true
    $start.Arguments = "-NoProfile -NonInteractive -File check.ps1 $($account.SID.Value) $((Get-FileHash $setup).Hash) $((Get-FileHash $exe).Hash)"
    $child = [Diagnostics.Process]::Start($start)
    $errors = $child.StandardError.ReadToEndAsync()
    if (!$child.WaitForExit(180000)) {
        $child.Kill($true)
        throw 'Standard-user setup timed out.'
    }
    if ($child.ExitCode -ne 0) { throw "Standard-user setup failed ($($child.ExitCode)): $($errors.Result)" }
    Write-Host 'Verified asInvoker, protected-path rejection and standard-user setup, upgrade and uninstall.'
} finally {
    $password.Dispose()
    if ($account) {
        Remove-LocalUser -SID $account.SID
        $tempProfile = Get-CimInstance Win32_UserProfile -Filter "SID='$($account.SID.Value)' AND Special=FALSE"
        if ($tempProfile -and !$tempProfile.Loaded) { Remove-CimInstance -InputObject $tempProfile }
    }
    Remove-Item -LiteralPath $stage.FullName -Recurse -Force
}
