#!/bin/bash
# Integration test with synthetic selections and no desktop/audio access.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp src/*.rs "$tmp/"
cd "$tmp"
cat >>main.rs <<'RS'
#[test]
fn switch_selection(){
    let engine=Engine::start().unwrap();
    let (tx,rx)=mpsc::channel();
    let done=tx.clone();
    thread::spawn(move||dispatch(engine,rx,done).unwrap());
    let press=|text:&str| {
        fs::write("selection",text).unwrap();
        tx.send(Event::Read).unwrap();
    };
    let wait=|file:&str,expected:&str|{
        for _ in 0..200{
            if fs::read_to_string(file).unwrap_or_default()==expected{return}
            thread::sleep(Duration::from_millis(10));
        }
        panic!("{} should contain {}, got {:?}",file,expected,fs::read_to_string(file));
    };
    press("First");wait("played","First");
    press("Second");wait("played","FirstSecond");
    press(" Second ");wait("selections","xxx");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(fs::read_to_string("played").unwrap(),"FirstSecond");
    press("Slow");wait("busy","yes");
    press("Superseded");wait("selections","xxxxx");
    press("Newest");wait("played","FirstSecondNewest");
    press("");wait("selections","xxxxxxx");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(fs::read_to_string("played").unwrap(),"FirstSecondNewest");
}
RS
cat >wl-paste <<'SH'
#!/bin/sh
cat selection
printf x >>selections
SH
cat >pw-play <<'PY'
#!/usr/bin/python3
import os,time
data=os.read(0,4096)
if data:
    with open("played","ab") as f:f.write(data)
    time.sleep(3)
PY
cat >sandbox <<'PY'
#!/usr/bin/python3
import struct,sys,time
def send(b):
    sys.stdout.buffer.write(struct.pack('<I',len(b))+b)
    sys.stdout.buffer.flush()
send(b'24000')
while header:=sys.stdin.buffer.read(5):
    op,size=struct.unpack('<cI',header)
    b=sys.stdin.buffer.read(size)
    if b==b'Slow':
        with open('busy','w') as f:f.write('yes')
        time.sleep(.35)
    send(b)
PY
chmod +x sandbox wl-paste pw-play
rustc --edition=2021 --test main.rs -o check
PATH="$tmp:$PATH" ./check switch_selection
