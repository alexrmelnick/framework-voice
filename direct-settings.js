// SPDX-License-Identifier: MIT
const Gio = imports.gi.Gio;
const settings = new Gio.Settings({schema_id: 'org.gnome.shell'});
const id = 'framework-voice@local';
const enable = ARGV[0] === 'enable';
for (const key of ['disabled-extensions', 'enabled-extensions']) {
    const list = settings.get_strv(key).filter(name => name !== id);
    if (key === 'enabled-extensions' && enable) list.push(id);
    if (!settings.set_strv(key, list)) throw new Error('Cannot change ' + key);
}
Gio.Settings.sync();
if (enable && settings.get_boolean('disable-user-extensions'))
    print('GNOME user extensions are disabled. Enable them in Extensions before testing.');
