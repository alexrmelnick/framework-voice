// SPDX-License-Identifier: MIT
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const xml = `<node><interface name="local.FrameworkVoice.Input">
  <method name="Begin"><arg type="s" direction="out"/></method>
  <method name="Finish"><arg type="s" direction="in"/><arg type="b" direction="in"/><arg type="s" direction="out"/></method>
</interface></node>`;
const path = '/local/FrameworkVoice/Input';
const root = GLib.get_home_dir() + '/.local/share/framework-voice-native/';
function executable(pid) {
    try { return GLib.file_read_link('/proc/' + pid + '/exe'); }
    catch { return ''; }
}
function focusedWindow() {
    if (Main.sessionMode.isLocked || Main.sessionMode.currentMode !== 'user' ||
        Main.overview.visible || (global.stage.get_key_focus() && global.stage.get_key_focus() !== global.stage))
        return null;
    const win = global.display.focus_window;
    return win && win.get_pid() > 0 ? win : null;
}
function inputState() {
    const im = Main.inputMethod;
    if (!im?.currentFocus) return 'no-ime';
    const purpose = Clutter.InputContentPurpose;
    if (![purpose.NORMAL, purpose.ALPHA, purpose.TERMINAL, purpose.NAME,
        purpose.EMAIL, purpose.URL, purpose.PHONE, purpose.NUMBER, purpose.DIGITS]
        .filter(p => p !== undefined).includes(im.contentPurpose)) return 'protected';
    if (im.hasPreedit()) return 'preedit';
    return 'ready';
}
function reply(inv, status) {
    inv.return_value(new GLib.Variant('(s)', [status]));
}
export default class VoiceInput extends Extension {
    enable() {
        this._request = null;
        this._dbus = Gio.DBusExportedObject.wrapJSObject(xml, this);
        this._dbus.export(Gio.DBus.session, path);
    }
    disable() {
        this._dbus?.unexport();
        this._dbus = null;
        this._request = null;
    }
    BeginAsync(_params, inv) {
        const sender = inv.get_sender();
        const owner = this._dbus;
        // Authenticate the private bridge and its parent. Bind the result to
        // this exact bus connection so another caller cannot submit text.
        Gio.DBus.session.call('org.freedesktop.DBus', '/org/freedesktop/DBus',
            'org.freedesktop.DBus', 'GetConnectionUnixProcessID',
            new GLib.Variant('(s)', [sender]), new GLib.VariantType('(u)'),
            Gio.DBusCallFlags.NONE, 500, null, (bus, result) => {
                try {
                    const [pid] = bus.call_finish(result).deepUnpack();
                    if (owner !== this._dbus || executable(pid) !== root + 'bridge')
                        return reply(inv, 'denied');
                    const [, bytes] = GLib.file_get_contents('/proc/' + pid + '/status');
                    const parent = new TextDecoder().decode(bytes).match(/^PPid:\s+(\d+)/m)?.[1];
                    if (!parent || executable(parent) !== root + 'framework-voice')
                        return reply(inv, 'denied');
                    this._request = null;
                    const win = focusedWindow();
                    if (!win) return reply(inv, 'other');
                    const state = inputState();
                    if (state === 'ready')
                        this._request = {sender, win, focus: Main.inputMethod.currentFocus, purpose: Main.inputMethod.contentPurpose};
                    reply(inv, state);
                } catch (e) {
                    reply(inv, 'unavailable');
                }
            });
    }
    FinishAsync([text, last], inv) {
        const req = this._request;
        if (!req || req.sender !== inv.get_sender()) return reply(inv, 'denied');
        try {
            if (focusedWindow() !== req.win || inputState() !== 'ready' ||
                Main.inputMethod.currentFocus !== req.focus || Main.inputMethod.contentPurpose !== req.purpose)
                return reply(inv, 'waiting');
            if (last) this._request = null;
            // No control characters or line breaks, including in unmarked terminals.
            if (!text || new TextEncoder().encode(text).length > 3900 ||
                /[\u0000-\u001f\u007f-\u009f\u2028\u2029]/u.test(text))
                return reply(inv, 'unsupported');
            Main.inputMethod.commit(text);
            reply(inv, 'committed');
        } catch {
            this._request = null;
            reply(inv, 'unavailable');
        }
    }
}
