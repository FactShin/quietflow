# Makes the test recording tools\test-speech.wav (16 kHz, mono, 16-bit) with Windows' built-in
# voice, for checking speech-to-text. The installer tests listen for "Tuesday" and "door" in it.
param([string]$Out = (Join-Path $PSScriptRoot "test-speech.wav"))
Add-Type -AssemblyName System.Speech
if (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path (Get-Location) $Out }
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$s.SetOutputToWaveFile($Out, $fmt)
$s.Speak("Um so I think the delivery will uh arrive on Monday, no wait, Tuesday morning. Please leave it by the door.")
$s.Dispose()
