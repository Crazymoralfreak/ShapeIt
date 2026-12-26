#!/usr/bin/env bash
# Builds the "Local AI" component of a release (plan Д-29): llama.cpp's
# llama-server and a small open model, in one archive that goes next to
# the program as the folder local-ai/. Every download is pinned by version
# and checked by SHA256; nothing unchecked goes into a release.
#
#   packaging/local-ai.sh <platform> <archive.zip>
#
# platform: windows-x86_64, windows-aarch64, darwin-aarch64, darwin-x86_64,
# linux-x86_64.
set -euo pipefail

platform=$1
archive=$2

LLAMA_TAG=b13581
LLAMA_COMMIT=50283ac0e2d0eb3ff3b7b12cbf24cb46ffad9abb
LLAMA_LICENSE_SHA=94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d
MODEL_REPO=Qwen/Qwen3-1.7B-GGUF
MODEL_REVISION=90862c4b9d2787eaed51d12237eafdfe7c5f6077
MODEL_FILE=Qwen3-1.7B-Q8_0.gguf
MODEL_SHA=061b54daade076b5d3362dac252678d17da8c68f07560be70818cace6590cb1a
MODEL_LICENSE_SHA=5de36594c10839788a8c589443a8ef9d8b8d17c65a1b5807206ae037fc36c6bd

# The CPU builds: they run on any machine of the platform; macOS builds
# use Metal. darwin-x86_64 has no published build and is built from source.
case "$platform" in
  windows-x86_64)  build=llama-$LLAMA_TAG-bin-win-cpu-x64.zip;   build_sha=9760b160c061e02bb024f2d64de00a08dd5cd449654b4a831f13d350be3703a4 ;;
  windows-aarch64) build=llama-$LLAMA_TAG-bin-win-cpu-arm64.zip; build_sha=621c9f1065cae029e4ea886721b5c1ac9d081f1a9358bd14c17b68cf818ad249 ;;
  darwin-aarch64)  build=llama-$LLAMA_TAG-bin-macos-arm64.tar.gz; build_sha=e7d2987f02ab75cd3d26a7fcdb5a342dc0598171625d631b4da5dd0fd1847fe7 ;;
  linux-x86_64)    build=llama-$LLAMA_TAG-bin-ubuntu-x64.tar.gz; build_sha=f30eb3ad0f35bfe50349a894aeec289b9ed42f85fa2892e09b36ca4219862576 ;;
  darwin-x86_64)   build= ;;
  *) echo "unknown platform $platform" >&2; exit 2 ;;
esac

agent="ShapeIt-build"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
out="$work/local-ai"
mkdir -p "$out"

fetch() { # url file sha256
  curl -fsSL --retry 3 -A "$agent" -o "$2" "$1"
  if command -v sha256sum >/dev/null; then
    echo "$3  $2" | sha256sum -c -
  else
    echo "$3  $2" | shasum -a 256 -c -
  fi
}

if [ -n "$build" ]; then
  fetch "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA_TAG/$build" "$work/$build" "$build_sha"
  mkdir -p "$work/build"
  case "$build" in
    *.zip) unzip -q "$work/$build" -d "$work/build" ;;
    *) tar -xzf "$work/$build" -C "$work/build" ;;
  esac
else
  git clone -q --depth 1 --branch "$LLAMA_TAG" https://github.com/ggml-org/llama.cpp "$work/src"
  [ "$(git -C "$work/src" rev-parse HEAD)" = "$LLAMA_COMMIT" ] || { echo "llama.cpp tag moved" >&2; exit 1; }
  cmake -S "$work/src" -B "$work/src/out" -DCMAKE_BUILD_TYPE=Release \
    -DLLAMA_CURL=OFF -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF \
    -DGGML_METAL=OFF -DGGML_NATIVE=OFF -DBUILD_SHARED_LIBS=OFF -DCMAKE_OSX_ARCHITECTURES=x86_64
  cmake --build "$work/src/out" --config Release --target llama-server -j 4
  mkdir -p "$work/build"
  cp "$work/src/out/bin/llama-server" "$work/build/"
fi

# llama-server and the libraries next to it; the other tools stay out.
server=$(find "$work/build" -type f \( -name llama-server -o -name llama-server.exe \) | head -n 1)
[ -n "$server" ] || { echo "no llama-server in $build" >&2; exit 1; }
dir=$(dirname "$server")
cp "$server" "$out/"
find "$dir" -maxdepth 1 -type f \( -name '*.dll' -o -name '*.dylib' -o -name '*.so' -o -name '*.so.*' -o -name '*.metal' -o -name 'LICENSE*' \) \
  -exec cp {} "$out/" \;
chmod +x "$out"/llama-server* 2>/dev/null || true

fetch "https://raw.githubusercontent.com/ggml-org/llama.cpp/$LLAMA_COMMIT/LICENSE" "$out/LICENSE-llama.cpp.txt" "$LLAMA_LICENSE_SHA"
fetch "https://huggingface.co/$MODEL_REPO/resolve/$MODEL_REVISION/LICENSE" "$out/LICENSE-$MODEL_FILE.txt" "$MODEL_LICENSE_SHA"
fetch "https://huggingface.co/$MODEL_REPO/resolve/$MODEL_REVISION/$MODEL_FILE" "$out/$MODEL_FILE" "$MODEL_SHA"

cat > "$out/README.txt" <<EOF
ShapeIt Local AI

Put this folder, local-ai, next to the ShapeIt program (in the portable
folder, or the install folder), and the chat works without any address:
the model runs on this computer, only on 127.0.0.1, and nothing leaves it.

llama.cpp $LLAMA_TAG (MIT), https://github.com/ggml-org/llama.cpp
$MODEL_FILE (Apache-2.0), https://huggingface.co/$MODEL_REPO
EOF

rm -f "$archive"
# cmake's tar writes zip on every runner, with no zip program needed.
abs_archive=$(cd "$(dirname "$archive")" && pwd)/$(basename "$archive")
(cd "$work" && cmake -E tar cf "$abs_archive" --format=zip local-ai)
ls -la "$abs_archive"
