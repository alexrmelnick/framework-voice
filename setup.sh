#!/bin/bash
set -euo pipefail
umask 077
cd "$(dirname "$0")"
dest=$HOME/.local/share/framework-voice-native
unit=$HOME/.config/systemd/user/framework-voice.service
[[ $EUID != 0 && $(uname -m) == x86_64 ]] || { echo 'Run as your regular Fedora x86-64 desktop user.'; exit 1; }
ext=$HOME/.local/share/gnome-shell/extensions/framework-voice@local
launcher=$HOME/.local/share/applications/chatgpt.desktop
if [[ ${1:-} == uninstall || ${1:-} == remove-direct ]]; then
  [[ -f $dest/.owned ]] || exit 1
  if [[ -f $ext/.framework-voice ]]; then
    gjs direct-settings.js disable
    rm -f "$ext/extension.js" "$ext/metadata.json" "$ext/.framework-voice"
    rmdir "$ext" || true
  fi
  if [[ -f $dest/launcher-copy ]] && cmp -s "$dest/launcher-copy" "$launcher"; then
    rm -f "$launcher"
  fi
  rm -f "$dest/bridge" "$dest/launcher-copy"
  if [[ ${1:-} == remove-direct ]]; then exit 0; fi
fi
if [[ ${1:-} == uninstall ]]; then
  [[ -f $dest/.owned ]] || exit 1
  (cd "$dest"; bash shortcuts remove)
  systemctl --user disable --now framework-voice.service || true
  rm -f "$unit"
  systemctl --user daemon-reload
  rm -rf -- "$dest"
  exit
fi
[[ ! -e $dest || -f $dest/.owned ]] || exit 1
[[ ! -e $unit || -f $dest/.owned ]] || exit 1
[[ ! -f $HOME/.local/share/framework-voice/.owned ]] || { echo 'Remove the earlier Python shortcuts first.'; exit 1; }
fetch(){ curl -q -fLsS --proto '=https' --retry 3 "$1" -o "$2"; }
asset(){
  local name=$2 digest
  fetch "https://api.github.com/repos/k2-fsa/sherpa-onnx/releases/tags/$1" "$tmp/release.json"
  digest=$(jq -er --arg n "$name" '.assets[]|select(.name==$n)|(.digest // "missing")|ltrimstr("sha256:")' "$tmp/release.json")
  [[ $digest =~ ^[0-9a-f]{64}$ || ( $digest == missing && $1 == tts-models ) ]] || exit 1
  fetch "https://github.com/k2-fsa/sherpa-onnx/releases/download/$1/$name" "$tmp/archive"
  if [[ $digest == missing ]]; then
    echo 'Upstream did not publish a digest for this voice. HTTPS only.'
    sha256sum "$tmp/archive"
  else
    echo "$digest  $tmp/archive" | sha256sum -c -
  fi
}
if [[ ${1:-} == voice ]]; then
  source ./voice.sh
  exit 0
fi
build_dialog() {
  gcc -O2 -Wall listening.c -o "$1" $(pkg-config --cflags --libs gobject-2.0) -l:libgtk-4.so.1
}
if [[ ${1:-} == direct ]]; then
  [[ -f $dest/.owned && -x $dest/runtime/engine ]] || { echo 'Run bash setup.sh first.' >&2; exit 1; }
  [[ ! -e $ext || -f $ext/.framework-voice ]] || { echo 'Unmanaged extension exists.' >&2; exit 1; }
  mkdir -p target/release
  gcc -Wall -O2 bridge.c -o target/release/bridge $(pkg-config --cflags --libs gio-2.0)
  bash setup.sh update
  install -m700 target/release/bridge "$dest/bridge.new"
  mv -f "$dest/bridge.new" "$dest/bridge"
  mkdir -p "$ext"
  touch "$ext/.framework-voice"
  install -m600 direct/metadata.json direct/extension.js "$ext/"
  gjs direct-settings.js enable
  # Enable the Wayland IME for the Fedora ChatGPT launcher only. Respect
  # existing per-user overrides, including edits after our first install.
  if [[ ! -e $launcher && -f /usr/share/applications/chatgpt.desktop ]] &&
      grep -q '^Exec=chatgpt %U$' /usr/share/applications/chatgpt.desktop; then
    mkdir -p "$(dirname "$launcher")"
    sed 's/^Exec=chatgpt %U$/Exec=chatgpt --ozone-platform=wayland --enable-wayland-ime --wayland-text-input-version=3 %U/' /usr/share/applications/chatgpt.desktop > "$dest/launcher-copy"
    install -m600 "$dest/launcher-copy" "$launcher"
  fi
  echo 'Direct input installed. Save your work, log out of GNOME and back in, then launch ChatGPT from Activities.'
  exit 0
fi
if [[ ${1:-} == update ]]; then
  [[ -f $dest/.owned && -x $dest/runtime/engine ]] || { echo 'Run bash setup.sh first.' >&2; exit 1; }
  cargo test --offline
  cargo build --offline --release
  gcc -Wall -O2 focus.c -o target/release/focus $(pkg-config --cflags --libs atspi-2 gobject-2.0)
  install -m700 target/release/focus "$dest/focus.new"
  build_dialog target/release/listening
  install -m700 target/release/listening "$dest/listening.new"
  install -m700 target/release/framework-voice "$dest/framework-voice.new"
  systemctl --user stop framework-voice.service
  mv -f "$dest/focus.new" "$dest/focus"
  mv -f "$dest/listening.new" "$dest/listening"
  mv -f "$dest/framework-voice.new" "$dest/framework-voice"
  rm -f "$XDG_RUNTIME_DIR/framework-voice.sock"
  systemctl --user start framework-voice.service
  for i in {1..200}; do
    if [[ -S $XDG_RUNTIME_DIR/framework-voice.sock ]] && systemctl --user is-active --quiet framework-voice.service; then
      echo 'Continuous dictation ready'
      exit 0
    fi
    sleep .1
  done
  journalctl --user -u framework-voice.service -n 15 --no-pager
  exit 1
fi
activate_service() {
  local service=framework-voice.service
  systemctl --user stop "$service" || true
  if [[ -S $XDG_RUNTIME_DIR/framework-voice.sock ]]; then rm -f "$XDG_RUNTIME_DIR/framework-voice.sock"; fi
  install -m600 framework-voice.service "$unit"
  systemctl --user daemon-reload
  systemctl --user reset-failed "$service" 2>/dev/null || true
  systemctl --user enable "$service"
  if systemctl --user start "$service"; then
    for i in {1..200}; do
      if [[ -S $XDG_RUNTIME_DIR/framework-voice.sock ]] && systemctl --user is-active --quiet "$service"; then
        (cd "$dest"; bash shortcuts install)
        echo 'Framework Voice ready'
        return 0
      fi
      sleep .1
    done
  fi
  echo 'Voice startup failed. Recent service messages follow.' >&2
  journalctl --user -u "$service" -n 20 --no-pager >&2 || true
  systemctl --user stop "$service" || true
  return 1
}
if [[ ${1:-} == rebind ]]; then
  [[ -f $dest/.owned ]] || exit 1
  install -m700 shortcuts "$dest/shortcuts"
  since=$(date '+%F %T')
  (cd "$dest"; bash shortcuts install)
  sleep 1
  if journalctl --user --since "$since" --no-pager -o cat | grep -F 'Failed to grab accelerator' | grep -F frameworkvoicedictate; then
    echo 'GNOME still holds the media key. Save your work, log out and back in, then try again.' >&2
    exit 1
  fi
  echo 'Shortcut refresh requested. Test the Framework key in Text Editor.'
  exit 0
fi
if [[ ${1:-} == repair ]]; then
  [[ -f $dest/.owned && -x $dest/framework-voice && -x $dest/runtime/engine ]] || {
    echo 'No existing installation found. Run bash setup.sh first.' >&2
    exit 1
  }
  install -m700 shortcuts "$dest/shortcuts"
  activate_service
  exit 0
fi
sudo dnf install git rust cargo gcc at-spi2-core-devel pkgconf-pkg-config jq bubblewrap pipewire-utils zenity libnotify wl-clipboard bzip2
cargo test --offline
cargo build --offline --release
mkdir -p "$HOME/.cache"
tmp=$(mktemp -d "$HOME/.cache/framework-voice.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
stage=$tmp/stage
mkdir -p "$stage/runtime"
build_dialog "$stage/listening"
install -m700 target/release/framework-voice sandbox shortcuts "$stage/"
gcc -Wall -O2 focus.c -o "$stage/focus" $(pkg-config --cflags --libs atspi-2 gobject-2.0)
echo 'Downloading native inference runtime'
asset v1.12.39 sherpa-onnx-v1.12.39-linux-x64-shared.tar.bz2
mkdir "$tmp/sdk"
tar -xjf "$tmp/archive" --strip-components=1 -C "$tmp/sdk"
cp -a "$tmp/sdk/lib" "$stage/runtime/"
gcc -O2 -Wall -Werror=implicit-function-declaration engine.c -I"$tmp/sdk/include" -L"$tmp/sdk/lib" -Wl,-rpath-link,"$tmp/sdk/lib" -lsherpa-onnx-c-api -o "$stage/runtime/engine"
echo 'Downloading Lessac'
voice=vits-piper-en_US-lessac-medium
asset tts-models "$voice.tar.bz2"
tar -xjf "$tmp/archive" -C "$stage/runtime" "$voice"
echo 'Downloading Whisper'
repo=csukuangfj/sherpa-onnx-whisper-base.en
fetch "https://huggingface.co/api/models/$repo/revision/main?blobs=true" "$tmp/meta"
rev=$(jq -er .sha "$tmp/meta")
[[ $rev =~ ^[0-9a-f]{40}$ ]]
for part in encoder.int8.onnx decoder.int8.onnx tokens.txt; do
  file=base.en-$part
  fetch "https://huggingface.co/$repo/resolve/$rev/$file" "$stage/runtime/$file"
  hash=$(jq -er --arg f "$file" '.siblings[]|select(.rfilename==$f)|(.lfs.sha256 // .blobId)' "$tmp/meta")
  if [[ $hash =~ ^[0-9a-f]{64}$ ]]; then
    echo "$hash  $stage/runtime/$file" | sha256sum -c -
  else
    [[ $(git hash-object "$stage/runtime/$file") == "$hash" ]]
  fi
done
timeout 120 "$stage/framework-voice" test
mkdir -p "$dest" "$(dirname "$unit")"
if [[ -f $dest/.owned ]]; then systemctl --user stop framework-voice.service; fi
touch "$dest/.owned"
cp -a "$stage/." "$dest/"
activate_service
