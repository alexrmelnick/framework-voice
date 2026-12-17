# Framework Voice

Offline English dictation and read-aloud for GNOME on Wayland. Use the Framework logo key to dictate into the focused app or hold Shift and press it to hear selected text. The Rust service keeps Whisper and one speech synthesizer in memory. Speech processing runs on the CPU.

Tested on a Framework Laptop 13 Pro running Fedora Workstation 45 (x86-64) and GNOME 51. This is an independent project. The default shortcut uses `XF86AudioMedia`, so another keyboard with a media launcher key can work too.

## Install

Run these commands from a GNOME desktop terminal as your regular user.

```bash
git clone https://github.com/alexrmelnick/framework-voice.git
cd framework-voice
bash setup.sh
```

The installer uses sudo for DNF packages, downloads the inference SDK and models, builds locally and tests speech synthesis against recognition. It replaces the default media launcher shortcut and enables a systemd user service. Once installed, normal use works offline. The base install uses Piper Lessac.

For the original Kokoro English voice, run `bash setup.sh voice af`. For broader input support on GNOME 51, read [Direct input](#direct-input-on-gnome-51) before running `bash setup.sh direct`. Both are optional.

## Controls

| Action | Shortcut |
| --- | --- |
| Start dictating | Framework key |
| Finish and insert | Framework key again or Enter |
| Discard the entire take | Escape |
| Read the selected text | Shift + Framework key |
| Switch to a different passage | Select new text and press Shift + Framework key |
| Stop reading | Repeat the shortcut with the same or an empty selection |

Pausing does not end a recording. The editable transcript dialog appears if direct insertion is unavailable. Only choosing Copy writes the clipboard. Some apps retain an old Wayland primary selection after deselection. Avoid dictating passwords or changing fields during recording.

## Development

```bash
cargo test --offline
bash check-switch.sh
node check-direct.js
```

The selection test uses Python 3 and shell fixtures. The extension test uses Node.js mocks. Neither is required for ordinary playback or dictation. Test microphone capture, insertion and playback manually in a GNOME session.

## Implementation

GNOME launches the small Rust client to send a Unix datagram. The same executable runs as a systemd user service. Both models stay loaded in a separate native process. The service sleeps when idle. PipeWire utilities, Zenity and an AT-SPI helper run on demand. The microphone window previews the most recent 160 characters. Partial recognition runs approximately every two seconds when the engine is available. Draft words may change. Pauses and internal windows of up to 12 seconds trigger a fresh decode. Only the final result goes to the field. This uses more CPU during dictation. The splitter prefers quiet boundaries and uses a one-second overlap for uninterrupted speech. Word matching is approximate, so check the transcript near joins. Very quiet audio may be skipped. The transcript and any pending audio use RAM. Reading uses bounded buffering and short initial chunks. One job at a time. Playback is stopped separately from inference. New speech can wait for the in-flight phrase to finish generating. Desktop helper startup, model compute, and audio buffering contribute latency.

## Trust and privacy

No cloned repositories, Cargo dependencies or remote installation scripts. Native model integration uses the Sherpa-ONNX C API. SDK download requires a matching GitHub asset digest. Voice archive uses a digest when published, otherwise HTTPS only. Whisper files are checked against metadata for one Hugging Face revision. These checks rely on the upstream hosts. They are not independent authenticity checks or a source audit. The SDK supplies headers to the local compiler. Only use trusted downloads.

Bubblewrap isolates inference from the host network and home directory, mounting /usr and the runtime directory read-only. The desktop service uses Unix sockets, including the session bus, and necessarily has access to audio, selected text and accessibility services. No microphone capture while idle. The app does not intentionally log or save recordings or transcripts. Memory, desktop services, clipboard managers and destination apps can retain content. Only use with trusted local apps. The model worker is long-lived and handles both inputs. Do not rely on secure erasure.

## Diagnostics and removal

Run `bash setup.sh update` between recordings to update the controller and timer offline using existing models. This restarts the service and keeps shortcuts intact.

Run `bash setup.sh repair` to refresh the service and shortcuts without rebuilding or downloading models.

- Check service status with `systemctl --user status framework-voice`.
- View startup errors with `journalctl --user -u framework-voice -n 40`.
- Check resident memory and CPU with `systemctl --user show framework-voice -p MemoryCurrent -p CPUUsageNSec`.
- Restart with `systemctl --user restart framework-voice`.
- Remove with `bash setup.sh uninstall`. This removes the user service, its files and shortcuts. System packages remain installed.

Original source is [MIT licensed](LICENSE). Third-party models and binaries retain their upstream licenses. No models or binaries are included.

## Direct input on GNOME 51

After the base installation, run `bash setup.sh direct` in this folder. Save your work, log out of GNOME, log back in and launch apps normally. No root access or model downloads are needed for this update. The installer enables a local GNOME Shell extension and adds a per-user ChatGPT desktop entry with Wayland IME flags only if no user override exists. The override can shadow future desktop-entry changes from the package. Run `bash setup.sh remove-direct` to remove this integration and the unmodified launcher override. The original accessibility helper remains available.

The extension has no app allowlist. It uses GNOME's current input method, checks the calling bridge process and parent, and ties the final commit to the original session bus connection, window, input focus and content purpose. It does not request surrounding text, synthesize keys or read or write the clipboard. The completed transcript travels over the local session bus in UTF-8 chunks. Apps without input-method support use AT-SPI where possible. If neither works, the editable dialog still requires your explicit choice to copy. GNOME accepting a commit cannot guarantee the application rendered it. If focus changes during a long insertion, check for partial text before copying.

Do not switch tabs or fields during dictation. A Wayland input focus can be shared across fields in a single window. Avoid password prompts, including ones in terminals that cannot advertise a password field. The extension rejects control characters and line breaks. It never sends Enter. Applications can still assign their own behavior to text.

Check activation with `gnome-extensions info framework-voice@local` and `journalctl --user -u framework-voice.service -n 15`. An offline status means the extension was unreachable. A no-ime status means GNOME did not have an active text input for that field. For the mock checks, run `node check-direct.js`. Node is only needed for tests.

## Offline voice selection

Run `bash setup.sh voice af` for the original English Kokoro v0.19 speaker 0 at normal speed. This is the default for `bash setup.sh voice`. Alloy is speaker 0 in a separate v1.0 model.

For an existing install, run `bash setup.sh voice preview` to compare Heart, Bella, Michael, Emma and George without changing the current voice. The first Kokoro command downloads matching Sherpa-ONNX 1.12.39 headers and the selected upstream model archive. It uses the same asset checks as setup and keeps the extracted model and headers for offline reuse. Preview loads a temporary second engine.

Use `bash setup.sh voice heart` to switch, `bash setup.sh voice list` to show the supported English voice names, and `bash setup.sh voice lessac` to restore Piper. Run between recordings. The switch tests synthesis with local Whisper first, then restarts the service. No GNOME logout or shortcut changes. Only the selected model is loaded during regular use. The live engine reports its sample rate so Kokoro plays at 24 kHz and Piper at 22.05 kHz.

## Faster speech startup

For the installed English af voice, run `bash setup.sh voice af` between recordings to rebuild both the engine and reader using cached files. The first phrase targets 24 characters, with larger chunks as audio queues. Kokoro af uses eight CPU threads during synthesis and PipeWire requests 25 ms latency. The reader shortens quiet padding at startup and at mid-sentence joins. Faster starts can introduce a pause at the first phrase boundary and use more CPU during playback.
