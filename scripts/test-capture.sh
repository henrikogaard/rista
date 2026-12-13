#!/usr/bin/env bash
set -euo pipefail
output="${TMPDIR:-/tmp}/rista-capture-tests-$$"
trap 'rm -f "$output"' EXIT
xcrun swiftc -warnings-as-errors -parse-as-library macos/capture/{Transfer,ShareController,Tests}.swift -o "$output"
"$output"
