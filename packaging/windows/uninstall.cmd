@echo off
rem Leaves this file before running the script, which deletes it.
(goto) 2>nul & powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0uninstall.ps1" %* & pause
