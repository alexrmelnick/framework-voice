// Run with: node check-direct.js
const vm = require('node:vm');
const assert = require('node:assert/strict');
const source = require('node:fs').readFileSync('direct/extension.js','utf8')
    .replace(/^import .*$/gm,'').replace('export default class','class');
const window = {get_pid:()=>44};
const display = {focus_window:window};
const purpose = {NORMAL:0, TERMINAL:1, PASSWORD:2};
const commits=[];
const im={currentFocus:{},contentPurpose:0,hasPreedit:()=>false,commit:t=>commits.push(t)};
const context = {
    TextEncoder,TextDecoder,Extension:class {},
    Main:{sessionMode:{currentMode:'user'},overview:{visible:false},inputMethod:im},
    global:{display,stage:{get_key_focus:()=>null}},
    Clutter:{InputContentPurpose:purpose},
    GLib:{get_home_dir:()=>'/home/test',Variant:class {constructor(t,v){this.values=v}},
        VariantType:class {},file_read_link:p=>'/home/test/.local/share/framework-voice-native/'+
            (p==='/proc/17/exe'?'bridge':'framework-voice'),
        file_get_contents:()=>[true,new TextEncoder().encode('PPid: 16')]},
    Gio:{DBusCallFlags:{NONE:0},DBus:{session:{call(...args) {
        args.at(-1)({call_finish:()=>({deepUnpack:()=>[17]})},null);
    }}}}
};
const ext=vm.runInNewContext(source+'\nnew VoiceInput()',context);
let result;
function inv(name='A'){return {get_sender:()=>name,return_value:x=>{result=x.values[0]}}}
function begin(expected='ready'){ext.BeginAsync([],inv());assert.equal(result,expected)}
function finish(text,expected,sender='A',last=true){
    ext.FinishAsync([text,last],inv(sender));assert.equal(result,expected);
}
begin();finish('bad','denied','B');
display.focus_window={get_pid:()=>44};finish('bad','waiting');
display.focus_window=window;finish('text','committed');finish('again','denied');
im.contentPurpose=2;begin('protected');
im.contentPurpose=1;begin();finish('line\n','unsupported');
begin();finish('terminal','committed');
im.currentFocus=null;begin('no-ime');
im.currentFocus={};im.contentPurpose=0;begin();finish('long','committed','A',false);
finish(' text','committed');
assert.deepEqual(commits,['text','terminal','long',' text']);
console.log('Direct input mock checks passed');
