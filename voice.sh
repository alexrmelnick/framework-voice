# SPDX-License-Identifier: MIT
# Called from setup.sh. Keep the current installation live during downloads and testing.
name=${2:-af}
model=kokoro-multi-lang-v1_0
names=(alloy aoede bella heart jessica kore nicole nova river sarah sky adam echo eric fenrir liam michael onyx puck santa alice emma isabella lily daniel fable george lewis)
case $name in
  list) printf '%s\n' "af ${names[*]} lessac"; exit 0 ;;
  af) sid=0; model=kokoro-en-v0_19 ;;
  preview) sid=3 ;;
  lessac) sid=-1 ;;
  *)
    sid=''
    for i in "${!names[@]}"; do
      if [[ ${names[i]} == "${name,,}" ]]; then sid=$i; break; fi
    done
    [[ -n $sid ]] || { echo 'Unknown voice. Run bash setup.sh voice list.' >&2; exit 1; }
    ;;
esac
[[ -f $dest/.owned && -x $dest/runtime/engine ]] || { echo 'Install Framework Voice first.' >&2; exit 1; }
tmp=$(mktemp -d "$dest/.voice.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
stage=$tmp/stage
mkdir "$stage"
# Hard-link immutable model data only. Unlink files before changing them.
cp -al "$dest/runtime" "$stage/runtime"
rm -f "$stage/runtime/kokoro.sid" "$stage/runtime/engine"
header=$dest/kokoro-sdk
if (( sid >= 0 )); then
  if [[ ! -f $header/sherpa-onnx/c-api/c-api.h ]]; then
    echo 'Fetching matching Sherpa-ONNX headers'
    asset v1.12.39 sherpa-onnx-v1.12.39-linux-x64-shared.tar.bz2
    mkdir "$tmp/sdk"
    tar -xjf "$tmp/archive" --strip-components=1 -C "$tmp/sdk"
    test -f "$tmp/sdk/include/sherpa-onnx/c-api/c-api.h"
    mkdir -p "$header"
    cp -a "$tmp/sdk/include/." "$header/"
  fi
  if [[ ! -d $dest/runtime/$model ]]; then
    echo "Downloading $model"
    asset tts-models "$model.tar.bz2"
    tar -xjf "$tmp/archive" -C "$tmp" "$model"
    required=(model.onnx voices.bin tokens.txt espeak-ng-data)
    if [[ $name != af ]]; then required+=(lexicon-us-en.txt lexicon-zh.txt); fi
    for f in "${required[@]}"; do
      [[ -e $tmp/$model/$f ]] || { echo "Missing $f" >&2; exit 1; }
    done
    mv "$tmp/$model" "$dest/runtime/$model"
    cp -al "$dest/runtime/$model" "$stage/runtime/"
  fi
  if [[ $name == af ]]; then echo "0 af"; else echo "$sid"; fi > "$stage/runtime/kokoro.sid"
fi
if [[ -f $header/sherpa-onnx/c-api/c-api.h ]]; then
  gcc -O2 -Wall -Werror=implicit-function-declaration engine.c -I"$header" -L"$stage/runtime/lib" \
      -Wl,-rpath-link,"$stage/runtime/lib" -lsherpa-onnx-c-api -o "$stage/runtime/engine"
else
  cp "$dest/runtime/engine" "$stage/runtime/engine"
fi
cargo build --release --offline
install -m700 target/release/framework-voice sandbox "$stage/"
if [[ $name == preview ]]; then
  "$stage/framework-voice" audition
  echo 'Preview finished. Your active voice is unchanged.'
  exit 0
fi
echo 'Testing the new voice with local Whisper before switching'
timeout 120 "$stage/framework-voice" test
cp -a "$dest/framework-voice" "$tmp/original"
cp -a "$dest/runtime/engine" "$tmp/old-engine"
if [[ -f $dest/runtime/kokoro.sid ]]; then cp "$dest/runtime/kokoro.sid" "$tmp/old.sid"; fi
service=framework-voice.service
start_voice() {
  rm -f "$XDG_RUNTIME_DIR/framework-voice.sock"
  systemctl --user reset-failed "$service" 2>/dev/null || true
  systemctl --user start "$service" || return 1
  for i in {1..200}; do
    if [[ -S $XDG_RUNTIME_DIR/framework-voice.sock ]] && systemctl --user is-active --quiet "$service"; then return 0; fi
    sleep .1
  done
  return 1
}
rollback() {
  trap - ERR INT TERM
  set +e
  echo 'Activation failed. Restoring the previous voice.' >&2
  systemctl --user stop "$service"
  mv -f "$tmp/original" "$dest/framework-voice"
  mv -f "$tmp/old-engine" "$dest/runtime/engine"
  rm -f "$dest/runtime/kokoro.sid"
  if [[ -f $tmp/old.sid ]]; then mv "$tmp/old.sid" "$dest/runtime/kokoro.sid"; fi
  start_voice
  exit 1
}
systemctl --user stop "$service"
trap rollback ERR INT TERM
mv -f "$stage/framework-voice" "$dest/framework-voice"
mv -f "$stage/runtime/engine" "$dest/runtime/engine"
rm -f "$dest/runtime/kokoro.sid"
if (( sid >= 0 )); then mv "$stage/runtime/kokoro.sid" "$dest/runtime/"; fi
start_voice || rollback
trap - ERR INT TERM
echo "Active voice: $name"
