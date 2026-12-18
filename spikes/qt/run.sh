#!/bin/sh
# Runs spike-qt with the given arguments; the environment (DV_BENCH_OUT, DV_REPO, ...) is
# passed through. The binary's rpath points at the Qt it was built against (QMAKE at build
# time), and Qt finds its plugins and QML modules relative to QtCore, so nothing else is
# needed on the build machine. To run against a Qt installed elsewhere, set QT_PREFIX to
# its prefix (the directory with lib/, plugins/ and qml/).
here=$(cd "$(dirname "$0")" && pwd)
if [ -n "$QT_PREFIX" ]; then
    export DYLD_FRAMEWORK_PATH="$QT_PREFIX/lib${DYLD_FRAMEWORK_PATH:+:$DYLD_FRAMEWORK_PATH}"
    export QT_PLUGIN_PATH="$QT_PREFIX/plugins"
    export QML_IMPORT_PATH="$QT_PREFIX/qml"
fi
exec "$here/target/release/spike-qt" "$@"
