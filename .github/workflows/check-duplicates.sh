#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Checks the libraries of the Linux build, including build tools and procedural macros. A library that
# comes in twice makes KinoChest larger and has to be updated twice. See DEPENDENCIES.md. Those in the
# programs themselves also need their licence texts in the notices: THIRD-PARTY-NOTICES.txt, or another
# file that is given.
set -euo pipefail
notices=${1:+$(realpath "$1")}
cd "$(dirname "$0")/../.."
notices=${notices:-THIRD-PARTY-NOTICES.txt}
target=x86_64-unknown-linux-gnu

# check EDGES LIBRARY=VERSIONS... names the libraries that may have more than one version, and how many.
# Fewer always pass.
check() {
    local edges=$1
    shift
    # Cargo marks a library that it has already listed with (*).
    cargo tree --locked --target "$target" --edges "$edges" --prefix none |
        awk -v edges="$edges" -v limits="$*" '
            BEGIN {
                count = split(limits, pairs, " ")
                for (i = 1; i <= count; i++) { split(pairs[i], pair, "="); most[pair[1]] = pair[2] }
            }
            $2 !~ /^v[0-9]+\.[0-9]+\.[0-9]+/ { print "Unexpected cargo tree output: " $0; failed = 1; next }
            !(($1, $2) in seen) { seen[$1, $2] = 1; versions[$1]++; list[$1] = list[$1] " " $2 }
            END {
                for (name in versions) {
                    libraries++
                    limit = (name in most) ? most[name] : 1
                    if (versions[name] > limit) {
                        print name " has " versions[name] " versions (" edges "), more than " limit ":" list[name]
                        failed = 1
                    }
                }
                if (failed || !libraries) exit 1
                print "PASS " libraries " libraries (" edges ")"
            }'
}

linked=(calloop=2 calloop-wayland-source=2 hashbrown=2 linux-raw-sys=2 miniz_oxide=2 phf=2
    phf_shared=2 rustix=2 smithay-client-toolkit=2 thiserror=2 tiny-skia=2 tiny-skia-path=2
    walkdir=2)
check normal,build "${linked[@]}" hashbrown=3 smol_str=2 syn=2 thiserror-impl=2
# These libraries end up in the programs. The other versions only serve build tools.
check normal,no-proc-macro "${linked[@]}"

# Apache-2.0 has one text for all in the notices. BSL-1.0 asks for none with a finished program.
cargo tree --locked --target "$target" --edges normal,no-proc-macro --prefix none |
    awk '
        NR == FNR {
            if (!match($0, /^[^ ]+ [0-9]+\.[0-9]+\.[0-9]+[^ ]*   /)) next
            library = substr($0, 1, RLENGTH - 3)
            licence[library] = substr($0, RLENGTH + 1)
            text[library] = sub(/   \[[0-9, ]+\]$/, "", licence[library])
            next
        }
        $1 == "kinochest" { next }
        {
            library = $1 " " substr($2, 2)
            if (library in seen) next
            seen[library] = 1
            libraries++
            if (!(library in licence)) {
                print library " is missing from the notices."
                failed = 1
            } else if (!text[library] && licence[library] !~ /(^|[ (])(Apache-2\.0|BSL-1\.0)($|[ )])/) {
                print library " (" licence[library] ") has no licence text in the notices."
                failed = 1
            }
        }
        END {
            if (failed || !libraries) exit 1
            print "PASS the notices cover the " libraries " libraries of the programs"
        }' "$notices" -
