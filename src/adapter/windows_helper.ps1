# Trackpad Windows helper. Called by the Rust Windows adapter.
# Commands: state, volume, mute, brightness, media, seek, openurl, openapp
param(
  [Parameter(Mandatory = $true)][string]$Cmd,
  [int]$Step = 0,
  [int]$Value = -1,
  [string]$Key = "",
  [long]$To = 0,
  [string]$Target = ""
)

$ErrorActionPreference = "SilentlyContinue"

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class TrackpadKeys {
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
  public static void Press(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); keybd_event(vk, 0, 2, UIntPtr.Zero); }
}
"@

function Send-Key([int]$vk) { [TrackpadKeys]::Press([byte]$vk) }

function Get-Brightness {
  try {
    $m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1
    if ($m) { return [int]$m.CurrentBrightness }
  } catch {}
  return $null
}

function Set-Brightness([int]$b) {
  $b = [Math]::Max(0, [Math]::Min(100, $b))
  try {
    $m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop | Select-Object -First 1
    if ($m) {
      Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{ Timeout = [uint32]1; Brightness = [byte]$b } | Out-Null
      return $true
    }
  } catch {}
  return $false
}

function Get-WinRtType([string]$typeName) {
  try { return [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime] } catch { return $null }
}

function Get-MediaSession {
  try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime -ErrorAction Stop
    Get-WinRtType "manager" | Out-Null
    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
      $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0]
    $task = $asTaskGeneric.MakeGenericMethod([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]).Invoke($null, @([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()))
    $task.Wait(-1) | Out-Null
    $mgr = $task.Result
    if (-not $mgr) { return $null }
    return $mgr.GetCurrentSession()
  } catch { return $null }
}

function Await-Bool($operation) {
  $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
  })[0]
  $task = $asTaskGeneric.MakeGenericMethod([bool]).Invoke($null, @($operation))
  $task.Wait(-1) | Out-Null
  return $task.Result
}

switch ($Cmd) {
  'state' {
    $out = @{ brightness = (Get-Brightness); playing = $null; positionMs = $null; durationMs = $null }
    $s = Get-MediaSession
    if ($s) {
      try {
        $tl = $s.GetTimelineProperties()
        $out.positionMs = [long]$tl.Position.TotalMilliseconds
        $out.durationMs = [long]($tl.EndTime - $tl.StartTime).TotalMilliseconds
        $out.playing = ([int]$s.GetPlaybackInfo().PlaybackStatus -eq 4)
      } catch {}
    }
    $out | ConvertTo-Json -Compress
    exit 0
  }
  'volume' {
    if ($Step -ge 0) { for ($i = 0; $i -lt $Step; $i++) { Send-Key 0xAF } }
    else { for ($i = 0; $i -lt (-$Step); $i++) { Send-Key 0xAE } }
    exit 0
  }
  'mute' {
    Send-Key 0xAD
    exit 0
  }
  'brightness' {
    if ($Value -ge 0) {
      if (Set-Brightness $Value) { Write-Output '{"ok":true}'; exit 0 }
      Write-Output '{"ok":false,"error":"brightness control is not available on this display"}'
      exit 1
    }
    $b = Get-Brightness
    Write-Output (@{ brightness = $b } | ConvertTo-Json -Compress)
    exit 0
  }
  'media' {
    switch ($Key) {
      'playpause' { Send-Key 0xB3 }
      'next' { Send-Key 0xB0 }
      'prev' { Send-Key 0xB1 }
    }
    exit 0
  }
  'seek' {
    $s = Get-MediaSession
    if (-not $s) { Write-Output '{"ok":false,"error":"no media session"}'; exit 2 }
    try {
      $ok = Await-Bool ($s.TryChangePlaybackPositionAsync($To))
      if ($ok) { Write-Output '{"ok":true}'; exit 0 }
      Write-Output '{"ok":false,"error":"the player refused the seek"}'
      exit 3
    } catch {
      Write-Output '{"ok":false,"error":"seek failed"}'
      exit 3
    }
  }
  'openurl' {
    if ($Target -match '^https?://') { Start-Process $Target; exit 0 }
    Write-Output '{"ok":false,"error":"only http and https URLs are allowed"}'
    exit 1
  }
  'openapp' {
    if ($Target.Trim().Length -gt 0) { Start-Process $Target; exit 0 }
    Write-Output '{"ok":false,"error":"empty app target"}'
    exit 1
  }
  default {
    Write-Output (@{ ok = $false; error = "unknown command" } | ConvertTo-Json -Compress)
    exit 1
  }
}
