NeonMulti for Windows
=====================

Install
  1. Extract the whole zip file.
  2. Double-click install.cmd. It needs no administrator rights.
  3. Open a NEW terminal.

Use
  neon run Main.java                compile and run a program
  neon run main.go                  the same for Go
  neon build Main.java              create Main.exe, which also runs without neon
  neon --help                       show all commands

You do not need Rust, clang or Java.

Uninstall
  Double-click uninstall.cmd in %LOCALAPPDATA%\Programs\Neon.

The folder "toolchain" contains parts of llvm-mingw (LLVM, clang, lld and mingw-w64),
https://github.com/mstorsjo/llvm-mingw. Its license is in toolchain\LICENSE.TXT.
