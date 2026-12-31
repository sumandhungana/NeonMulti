#!/bin/sh
# Compiles the program and saves what `java` prints for it. Needs JDK 21.
set -e
cd "$(dirname "$0")"
classes=$(mktemp -d)
javac --release 21 -d "$classes" calc/*.java
jar --create --file calc.jar --main-class calc.Main --date 2026-01-01T00:00:00Z -C "$classes" .
java -Dstdout.encoding=UTF-8 -jar calc.jar > expected.out 2> expected.err || true
rm -r "$classes"
