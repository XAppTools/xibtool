#!/bin/sh
# Run on a Mac with Xcode selected and an active desktop session.
set -eu
if [ "$#" -ne 1 ]; then
    echo "Usage: sh tests/appkit-reference.sh /path/to/xibtool" >&2
    exit 2
fi
compiler=$1
fixture_dir=$(CDPATH= cd -- "$(dirname -- "$0")/fixtures" && pwd)
probe_dir=$(dirname "$fixture_dir")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
xcrun ibtool --errors --warnings --notices --compile "$work/Apple.nib" "$fixture_dir/AppKitMainMenu.xib"
"$compiler" --platform macosx --compile "$work/Local.nib" "$fixture_dir/AppKitMainMenu.xib"
xcrun clang -fobjc-arc -framework AppKit "$probe_dir/AppKitProbe.m" -o "$work/probe"
"$work/probe" "$work/Apple.nib" > "$work/apple.txt"
"$work/probe" "$work/Local.nib" > "$work/local.txt"
diff -u "$work/apple.txt" "$work/local.txt"
xcrun ibtool --errors --warnings --notices --compile "$work/AppleWindow.nib" "$fixture_dir/AppKitWindow.xib"
"$compiler" --platform macosx --compile "$work/LocalWindow.nib" "$fixture_dir/AppKitWindow.xib"
xcrun clang -fobjc-arc -framework AppKit "$probe_dir/AppKitWindowProbe.m" -o "$work/window-probe"
"$work/window-probe" "$work/AppleWindow.nib" > "$work/apple-window.txt"
"$work/window-probe" "$work/LocalWindow.nib" > "$work/local-window.txt"
diff -u "$work/apple-window.txt" "$work/local-window.txt"
