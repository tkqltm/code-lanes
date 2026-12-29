#!/usr/bin/env bash
# release.sh - build everything and pack the release archive described in README.md ("Install").
#
#   scripts/release.sh <output folder>
#
# Writes <output folder>/code-lanes-<version>-linux-<cpu>.tar.gz and a .sha256 file beside it. The archive unpacks to code-lanes/
# with bin/, web/, readers/ and the license files. Same sources and tools give the same bytes: names are sorted, times come
# from SOURCE_DATE_EPOCH (default: the last commit, or 0 outside Git), owners are 0.
#
# Needs: cargo, a C compiler and Go 1.26 or newer; `npm ci` already run in readers/ts and `composer install --no-dev` in
# readers/php (their packages are packed as they are). Nothing is downloaded here: cargo runs with --offline unless
# CODE_LANES_RELEASE_ONLINE=1.
set -euo pipefail
export LC_ALL=C.UTF-8
[ $# -eq 1 ] || { sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 2; }
here=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
mkdir -p "$1"; out=$(cd "$1" && pwd -P)
target=${CARGO_TARGET_DIR:-$here/target}
net=(--offline); [ "${CODE_LANES_RELEASE_ONLINE:-0}" = 1 ] && net=()
need() { [ -e "$here/$1" ] || { echo "release.sh: $1 is missing: $2" >&2; exit 1; }; }
need readers/ts/node_modules/ts6 "run npm ci in readers/ts"
need readers/ts/node_modules/tsgo "run npm ci in readers/ts"
need readers/php/vendor/autoload.php "run composer install --no-dev in readers/php"
need THIRD_PARTY_LICENSES.txt "run scripts/third_party.py"

work=$(mktemp -d "${TMPDIR:-/tmp}/code-lanes-release.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
top=$work/code-lanes
mkdir -p "$top/bin"

# no path of this machine in the executables (an account name, for one), and the same bytes from another folder
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export CARGO_ENCODED_RUSTFLAGS=$(printf '%s\x1f' "--remap-path-prefix=$cargo_home=/cargo")--remap-path-prefix=$here=/code-lanes
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$here=/code-lanes"

echo "== Rust executables"
(cd "$here" && cargo build --release --locked "${net[@]}")
(cd "$here/readers/rust" && CARGO_TARGET_DIR="$target" cargo build --release --locked "${net[@]}")
echo "== Go reader"
(cd "$here/readers/go" && CGO_ENABLED=0 go build -trimpath -ldflags='-s -w' -o "$top/bin/code-lanes-golite" .)
for name in code-lanes code-lanesd code-lanes-hook code-lanes-tsread code-lanes-rsyn; do
  install -m 755 "$target/release/$name" "$top/bin/$name"
done

echo "== Go standard library types (so that Go need not be installed)"
std=$work/std; mkdir -p "$std"
root=$(go env GOROOT)
printf 'module stdtypes\n\ngo 1.21\n' > "$std/go.mod"
{
  echo 'package stdtypes'; echo 'import ('
  (cd "$root/src" && find . -name '*.go' ! -name '*_test.go' -printf '%h\n' | sort -u | sed 's#^\./##') \
    | grep -Ev '(^|/)(internal|vendor|testdata|cmd|builtin)(/|$)|^\.$' | sed 's/.*/\t_ "&"/'
  echo ')'
} > "$std/all.go"
(cd "$std" && GOROOT="$root" "$top/bin/code-lanes-golite" -ext=stdsrc -cache "$top/bin/go-std" > /dev/null 2> "$std/log") || { cat "$std/log" >&2; exit 1; }
[ -n "$(find "$top/bin/go-std" -name 'net%http.x' -print -quit)" ] || { echo "release.sh: the Go type cache is empty" >&2; exit 1; }

echo "== files"
cp -R "$here/web" "$top/web"
mkdir -p "$top/readers/rust"
for name in ts py php java; do cp -R "$here/readers/$name" "$top/readers/$name"; done
cp "$here/readers/rust/rasites.py" "$top/readers/rust/"
find "$top" \( -name __pycache__ -o -name .bin \) -type d -prune -exec rm -rf -- {} +
[ ! -d "$here/docs" ] || cp -R "$here/docs" "$top/" # the pictures and the language table README.md links to
stray=$(find "$top" -path "$top/bin" -prune -o \( -name node_modules -o -name vendor \) -prune -o -name '.*' ! -name .gitignore -print)
[ -z "$stray" ] || { printf '%s\n' "$stray" >&2; echo "release.sh: hidden files are not packed; remove them or build from a clean checkout" >&2; exit 1; }
for name in README.md README.ko.md LICENSE-MIT LICENSE-APACHE THIRD_PARTY.md THIRD_PARTY_LICENSES.txt; do cp "$here/$name" "$top/"; done
find "$top" -type l -print -quit | grep -q . && { find "$top" -type l >&2; echo "release.sh: symbolic links are not packed" >&2; exit 1; }
if found=$(grep -rlaF -- "$cargo_home/" "$top/bin") || found=$(grep -rlaF -- "$here/" "$top/bin"); then
  printf '%s\n' "$found" | head -5 >&2; echo "release.sh: a path of this machine is in the files above" >&2; exit 1
fi
chmod -R u=rwX,go=rX "$top"

version=$("$top/bin/code-lanes" --version | awk '{print $NF}')
when=${SOURCE_DATE_EPOCH:-$(git -C "$here" log -1 --format=%ct 2>/dev/null || echo 0)}
name=code-lanes-$version-linux-$(uname -m).tar.gz
tar --sort=name --mtime="@$when" --owner=0 --group=0 --numeric-owner -C "$work" -cf - code-lanes | gzip -9n > "$out/$name"
(cd "$out" && sha256sum "$name" > "$name.sha256")
ls -l "$out/$name"; cat "$out/$name.sha256"
