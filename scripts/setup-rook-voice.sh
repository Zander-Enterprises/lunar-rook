#!/usr/bin/env bash
# Build the local recognizer without system packages or a cloud account.
set -euo pipefail
root="${XDG_DATA_HOME:-$HOME/.local/share}/rook-voice"
temp="$(mktemp -d)"
trap 'rm -rf -- "$temp"' EXIT
git clone --depth 1 --branch v1.8.2 https://github.com/ggml-org/whisper.cpp.git "$temp/source"
test "$(git -C "$temp/source" rev-parse HEAD)" = 4979e04f5dcaccb36057e059bbaed8a2f5288315
cmake -S "$temp/source" -B "$temp/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DWHISPER_BUILD_TESTS=OFF
cmake --build "$temp/build" --target whisper-cli --parallel 4
curl --fail --location --retry 2 -o "$temp/base.bin" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin
echo "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe  $temp/base.bin" | sha256sum --check
"$temp/build/bin/whisper-cli" -m "$temp/base.bin" -f "$temp/source/samples/jfk.wav" -nt -np -l auto | grep -i 'your country'
install -d -m 700 "$root"
install -m 755 "$temp/build/bin/whisper-cli" "$root/whisper-cli"
install -m 600 "$temp/base.bin" "$root/ggml-base.bin"
