#!/bin/sh
# Compiles the programs and saves what `java` prints for those that are only here. Needs JDK 21.
set -e
cd "$(dirname "$0")"
classes=$(mktemp -d)
pack() { # archive, main class
    jar --create --file "$1" --main-class "$2" --date 2026-01-01T00:00:00Z -C "$classes" .
    rm -r "$classes"
    mkdir "$classes"
}
javac --release 21 -d "$classes" calc/*.java
pack calc.jar calc.Main
java -Dstdout.encoding=UTF-8 -jar calc.jar > expected.out 2> expected.err || true

# Text that `+` joins becomes calls of `StringBuilder`, as before Java 9.
for source in programs/*.java $(printf '../../programs/%s.java ' Arithmetic ArrayTypes ArrayValues \
    Builder Catching Constants ControlFlow Enums Exceptions Finally Inheritance MathLibrary \
    ObjectValues Statics Strings Switches Types Varargs) ../../failures/Init.java \
    ../../failures/Trace.java; do
    name=$(basename "$source" .java)
    javac -nowarn --release 21 -XDstringConcat=inline -d "$classes" "$source" 2> /dev/null
    main=$(cd "$classes" && find . -name "$name.class" | sed 's#^\./##; s#\.class$##' | tr / .)
    pack "programs/$name.jar" "$main"
done
for source in programs/*.java; do
    name=$(basename "$source" .java)
    java -Dstdout.encoding=UTF-8 -jar "programs/$name.jar" > "programs/$name.out"
done
rm -r "$classes"
