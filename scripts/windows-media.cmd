@echo off
setlocal
pushd "%~dp0" || exit /b 1
echo This downloads FFmpeg 9.1 for Windows x64 from the GyanD GitHub release.
echo It verifies SHA-256 and installs ffmpeg, ffplay and ffprobe in this folder.
echo Existing programs are preserved. No system settings are changed.
choice /M "Download the media tools"
if errorlevel 2 exit /b 0
for %%F in (ffmpeg.exe ffplay.exe ffprobe.exe) do if exist "%%F" (
 echo %%F already exists. Use a fresh Orbit folder.
 pause
 exit /b 1
)
set "STAGE=OrbitMedia-%RANDOM%-%RANDOM%"
mkdir "%STAGE%" || exit /b 1
curl.exe -fLS --proto "=https" --proto-redir "=https" -o "%STAGE%\media.zip" "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-full_build.zip" || goto failed
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath (Join-Path $env:STAGE 'media.zip') -Algorithm SHA256 -ErrorAction Stop).Hash -ne 'f9a83be8f97b8989a223a15e4af234accd0842bacf7c126af5a3aae759785e48') { exit 1 }" || goto failed
tar.exe -xf "%STAGE%\media.zip" -C "%STAGE%" --strip-components=2 "*/bin/ff*.exe" || goto failed
for %%F in (ffmpeg.exe ffplay.exe ffprobe.exe) do if not exist "%STAGE%\%%F" goto failed
for %%F in (ffmpeg.exe ffplay.exe ffprobe.exe) do move /-Y "%STAGE%\%%F" "." || goto failed
del "%STAGE%\media.zip"
rmdir "%STAGE%"
echo Media tools installed. Restart Orbit.
pause
popd
exit /b 0
:failed
echo Installation stopped. Check the connection, disk space, and package checksum.
pause
popd
exit /b 1
