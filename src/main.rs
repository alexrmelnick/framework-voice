// SPDX-License-Identifier: MIT
use std::sync::{Arc,Mutex};
use std::{env,fs,io::{self,Read,Write},os::unix::net::UnixDatagram,path::PathBuf,
    process::{Child,Command,Stdio},sync::mpsc::{self,Receiver},thread,time::Duration};
type Result<T> = io::Result<T>;
fn error(s:&str)->io::Error {io::Error::other(s)}
fn notice(s:&str){let _=Command::new("notify-send").args(["Framework Voice",s]).status();}
fn pipe(cmd:&mut Command,data:&[u8])->Result<bool>{
    let mut child=cmd.stdin(Stdio::piped()).spawn()?;
    let written=child.stdin.take().unwrap().write_all(data);
    let status=child.wait()?;
    written?;
    Ok(status.success())
}
struct Process(Child);
impl Drop for Process {fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
struct Engine(Process, &'static str);
impl Engine {
    fn start()->Result<Self>{
        let p=Command::new("./sandbox").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let mut engine=Self(Process(p),"");
        engine.1=match engine.receive()?.as_slice() {
            b"ready"|b"22050"=>"--rate=22050",
            b"24000"=>"--rate=24000",
            _=>return Err(error("model startup failed")),
        };
        Ok(engine)
    }
    fn receive(&mut self)->Result<Vec<u8>>{
        let out=self.0.0.stdout.as_mut().unwrap();
        let mut size=[0;4]; out.read_exact(&mut size)?;
        let n=u32::from_le_bytes(size) as usize;
        if n>16_000_000 {return Err(error("oversized response"))}
        let mut data=vec![0;n];out.read_exact(&mut data)?;Ok(data)
    }
    fn request(&mut self,kind:u8,data:&[u8])->Result<Vec<u8>>{
        let input=self.0.0.stdin.as_mut().unwrap();
        input.write_all(&[kind])?;
        input.write_all(&(data.len() as u32).to_le_bytes())?;
        input.write_all(data)?;
        self.receive()
    }
}
fn chunks(mut text:&str)->Vec<&str>{
    let mut parts=Vec::new();
    while !text.is_empty(){
        // Keep the first decode small. Grow the lookahead as audio queues up.
        let limit=match parts.len(){0=>24,1=>46,2=>86,3=>150,_=>260};
        let mut end=text.char_indices().nth(limit).map_or(text.len(),|p|p.0);
        if end<text.len() && text[end..].chars().nth(10).is_none() {
            end=text.len();
        }
        if end<text.len(){
            // Prefer complete sentences, then clauses, then whole words.
            let mut sentence=None;
            let mut clause=None;
            let mut word=None;
            let mut natural=None;
            for (i,c) in text.char_indices().take_while(|(i,_)| *i<=end){
                if i==0 || !c.is_whitespace(){continue}
                word=Some(i);
                if parts.is_empty() && i>=14 {
                    let last=text[..i].split_whitespace().next_back().unwrap_or("");
                    if !matches!(last,"the"|"a"|"an"|"to"|"of"|"and"|"or"|"for"|"in"|"on"|"with"|"is"|"are") {
                        natural=Some(i);
                    }
                }
                let before=text[..i].trim_end_matches(['"','’','”',')']);
                if before.ends_with(['.','!','?']) {sentence=Some(i)}
                if i>=12 && before.ends_with([',',';',':','—']) {clause=Some(i)}
            }
            end=sentence.or(clause).or(natural).or(word).unwrap_or(end);
        }
        parts.push(&text[..end]);text=text[end..].trim_start();
    }
    parts
}
// Only shorten the edges of generated clips. Keep room for soft consonants.
fn trim_tail(pcm:&mut Vec<u8>, rate:usize){
    let quiet=pcm.chunks_exact(2).rev().take(rate/4)
        .take_while(|p|i16::from_le_bytes([p[0],p[1]]).unsigned_abs()<=24).count();
    if quiet < pcm.len()/2 {
        pcm.truncate(pcm.len()-2*quiet.saturating_sub(rate*45/1000));
    }
}
fn trim_lead(pcm:&mut Vec<u8>, rate:usize){
    let frames=pcm.chunks_exact(2).take(rate/5);
    if let Some(first)=frames.into_iter().position(|p|i16::from_le_bytes([p[0],p[1]]).unsigned_abs()>24) {
        pcm.drain(..2*first.saturating_sub(rate*25/1000));
    }
}
// Each read owns a separate player. The shortcut handler can silence it
// even while the inference thread is waiting for Kokoro to finish a phrase.
type Player = Arc<Mutex<Option<Process>>>;
enum Event { Read, Dictate, Finished(u64) }
enum Job { Speak(Arc<str>, Player), Dictate }
struct Active {
    id: u64,
    selection: Option<Arc<str>>,
    stop: mpsc::Sender<()>,
    player: Player,
}
impl Active {
    fn cancel(&self) {
        let _=self.stop.send(());
        drop(self.player.lock().unwrap().take());
    }
}
fn selected_text() -> Result<String> {
    let selection=Command::new("wl-paste").args(["-pn","--type","text"]).output()?;
    if !selection.status.success(){return Ok(String::new())}
    Ok(String::from_utf8_lossy(&selection.stdout).trim().to_owned())
}
fn read(engine:&mut Engine,stop:&Receiver<()>, text:&str, slot:Player)->Result<()>{
    if stop.try_recv().is_ok(){return Ok(())}
    let mut player=Process(Command::new("pw-play").args(["--raw","--latency=25ms",engine.1,"--channels=1","--format=s16","-"]).stdin(Stdio::piped()).spawn()?);
    let mut input=player.0.stdin.take().unwrap();
    *slot.lock().unwrap()=Some(player);
    let (tx,rx)=mpsc::sync_channel::<Vec<u8>>(1);
    let writer=thread::spawn(move || -> Result<()> {for bytes in rx{input.write_all(&bytes)?}Ok(())});
    let parts=chunks(text.trim());
    let rate=if engine.1=="--rate=24000"{24000}else{22050};
    let mut trim_start=true;
    for (number,part) in parts.iter().enumerate(){
        if stop.try_recv().is_ok(){return Ok(())}
        let mut data=engine.request(b'r',part.as_bytes())?;
        if stop.try_recv().is_ok(){return Ok(())}
        if trim_start {trim_lead(&mut data,rate);}
        // Keep pauses at punctuation. Avoid a second artificial pause at
        // a mid-sentence split made only to reduce startup delay.
        trim_start=number+1<parts.len() && part.ends_with(char::is_alphanumeric);
        if trim_start {trim_tail(&mut data,rate);}
        if data.is_empty(){return Err(error("synthesis failed"))}
        loop {
            match tx.try_send(data){
                Ok(())=>break,
                Err(mpsc::TrySendError::Full(d))=>data=d,
                Err(_) if stop.try_recv().is_ok()=>return Ok(()),
                Err(_)=>return Err(error("playback failed"))
            }
            if stop.recv_timeout(Duration::from_millis(20)).is_ok(){return Ok(())}
        }
    }
    drop(tx);
    loop {
        {
            let mut guard=slot.lock().unwrap();
            let Some(player)=guard.as_mut() else {return Ok(())};
            if player.0.try_wait()?.is_some(){break}
        }
        if stop.recv_timeout(Duration::from_millis(20)).is_ok(){return Ok(())}
    }
    writer.join().map_err(|_|error("playback thread"))??;
    Ok(())
}
mod dictation;
// One connection per take. Only the finished transcript crosses the bus.
fn direct_input() -> Result<(Option<Process>, bool)> {
    use std::io::{BufRead, BufReader};
    if !std::path::Path::new("./bridge").exists() { return Ok((None,false)) }
    let mut child=Process(Command::new("./bridge").stdin(Stdio::piped())
        .stdout(Stdio::piped()).spawn()?);
    let mut state=String::new();
    BufReader::new(child.0.stdout.take().unwrap()).read_line(&mut state)?;
    match state.trim() {
        "ready" => Ok((Some(child),false)),
        "protected" => Ok((None,true)),
        status => {
            eprintln!("Framework Voice: input method unavailable ({status}), trying accessibility");
            Ok((None,false))
        }
    }
}
fn dictate(engine:&mut Engine,stop:&Receiver<()>)->Result<()>{
    let (direct,protected)=direct_input()?;
    if protected { notice("Dictation unavailable for this protected field.");return Ok(()) }
    let target=Command::new("./focus").output()?;
    if target.status.code()==Some(2){notice("Password field. Dictation disabled.");return Ok(())}
    let Some(text)=dictation::record(engine,stop)? else {return Ok(())};
    let bytes=text.trim().as_bytes();
    if bytes.is_empty(){notice("No speech detected.");return Ok(())}
    if let Some(mut bridge)=direct {
        let sent=bridge.0.stdin.take().unwrap().write_all(bytes).is_ok();
        if sent && bridge.0.wait()?.success(){ return Ok(()) }
        // Never insert twice if GNOME failed to acknowledge a commit.
    } else if bytes.len()<65536 && target.status.success() && !target.stdout.is_empty() {
        // GNOME restores focus asynchronously after the recording window closes.
        // Retry detection only, never send a second insert after a write.
        for delay in [0,60,120] {
            thread::sleep(Duration::from_millis(delay));
            let current=Command::new("./focus").output()?;
            if !current.status.success(){ continue }
            if current.stdout!=target.stdout { break }
            if pipe(Command::new("./focus").arg(String::from_utf8_lossy(&target.stdout).as_ref()),bytes).unwrap_or(false){
                return Ok(())
            }
            break
        }
    }
    let mut edit=Process(Command::new("zenity").args(["--text-info","--editable","--title=Dictation","--width=500","--height=220","--ok-label=Copy","--cancel-label=Discard"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
    edit.0.stdin.take().unwrap().write_all(bytes)?;
    let mut answer=Vec::new();edit.0.stdout.take().unwrap().read_to_end(&mut answer)?;
    if edit.0.wait()?.success(){pipe(&mut Command::new("wl-copy"),&answer)?;}
    Ok(())
}
fn main()->Result<()>{
    let action=env::args().nth(1).unwrap_or_default();
    let socket=PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or(error("no desktop session"))?).join("framework-voice.sock");
    match action.as_str(){
        "dictate"|"read"=>{UnixDatagram::unbound()?.send_to(action.as_bytes(),socket)?;return Ok(())},
        "serve"|"test"|"audition"=>{},
        _=>return Err(error("expected serve, test, read or dictate"))
    }
    env::set_current_dir(env::current_exe()?.parent().unwrap())?;
    let mut engine=Engine::start()?;
    if action=="audition" {
        if engine.1!="--rate=24000"{return Err(error("Install Kokoro first"))}
        for (name,sid) in [("Heart",3),("Bella",2),("Michael",16),("Emma",21),("George",26)] {
            println!("{name}");
            let sample=format!("Hi, I'm {name}. You know what surprised me? How quiet the beach gets just before sunrise.");
            let pcm=engine.request(128+sid,sample.as_bytes())?;
            if !pipe(Command::new("pw-play").args(["--raw",engine.1,"--channels=1","--format=s16","-"]),&pcm)?{
                return Err(error("playback failed"))
            }
        }
        return Ok(())
    }
    if action=="test"{
        for _ in 0..2{
            let audio=engine.request(b'r',b"Hello, this is a test of offline speech recognition.")?;
            let text=engine.request(b't',&audio)?;
            let transcript=String::from_utf8_lossy(&text);
            println!("Self-test: {transcript}");
            if !transcript.to_lowercase().contains("test"){return Err(error("round trip failed"))}
        }
        return Ok(())
    }
    let _=fs::remove_file(&socket);
    let listener=UnixDatagram::bind(socket)?;
    let (tx,rx)=mpsc::channel();
    let done=tx.clone();
    thread::spawn(move ||{
        let mut buf=[0;32];
        while let Ok(n)=listener.recv(&mut buf){
            let event=match &buf[..n] {
                b"read"=>Event::Read, b"dictate"=>Event::Dictate, _=>continue,
            };
            if tx.send(event).is_err(){break}
        }
    });
    dispatch(engine,rx,done)
}
fn dispatch(mut engine:Engine,rx:Receiver<Event>,done:mpsc::Sender<Event>)->Result<()> {
    let (job_tx,jobs)=mpsc::channel::<(u64,Job,Receiver<()>)>();
    thread::spawn(move ||while let Ok((id,job,stop_rx))=jobs.recv(){
        let result=match job {
            Job::Speak(text,player)=>read(&mut engine,&stop_rx,&text,player),
            Job::Dictate=>dictate(&mut engine,&stop_rx),
        };
        if result.is_err(){
            notice("Voice command failed. Check the microphone or audio output.");
            if engine.0.0.try_wait().ok().flatten().is_some(){std::process::exit(1)}
        }
        done.send(Event::Finished(id)).unwrap();
    });
    let mut active:Option<Active>=None;
    let mut id=0u64;
    for event in rx {
        let selection:Option<Arc<str>>=match event {
            Event::Finished(finished)=>{
                // Old completions must not clear a newer request.
                if active.as_ref().is_some_and(|a|a.id==finished){active=None}
                continue
            }
            Event::Dictate=>{
                if let Some(a)=&active {
                    if a.selection.is_none(){a.cancel()}
                    else {notice("Finish the current voice command first.")}
                    continue
                }
                None
            }
            Event::Read=>{
                if active.as_ref().is_some_and(|a|a.selection.is_none()){
                    notice("Finish dictation first.");
                    continue
                }
                let previous=active.take();
                if let Some(a)=&previous {a.cancel()}
                let text=selected_text().unwrap_or_default();
                if text.is_empty() || text.len()>50000 {
                    if previous.is_none() || !text.is_empty(){
                        notice("Select a passage of up to 50 KB in an app with primary selection.");
                    }
                    continue
                }
                if previous.as_ref().and_then(|a|a.selection.as_deref())==Some(text.as_str()){
                    continue
                }
                Some(Arc::from(text))
            }
        };
        id+=1;
        let (stop,stop_rx)=mpsc::channel();
        let player=Arc::new(Mutex::new(None));
        let job=match &selection {
            Some(text)=>Job::Speak(text.clone(),player.clone()),
            None=>Job::Dictate,
        };
        active=Some(Active{id,selection,stop,player});
        job_tx.send((id,job,stop_rx)).unwrap();
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn split_unicode(){let t="é".repeat(600);assert_eq!(chunks(&t).concat(),t);}
    #[test] fn prefer_sentences(){
        let t=format!("A whole sentence. {}", "another word ".repeat(24));
        assert_eq!(chunks(&t)[0],"A whole sentence.");
        assert_eq!(chunks(&t).join(" ").trim(),t.trim());
    }
    #[test] fn prefer_clauses(){
        let t=format!("A quieter voice, {}", "another word ".repeat(24));
        assert_eq!(chunks(&t)[0],"A quieter voice,");
    }
    #[test] fn short_opening(){
        let t="The weather is beautiful today, and the sun is shining over the beach while we walk along the shore and talk about what we should do for dinner tonight.";
        let parts=chunks(t);
        assert_eq!(parts[0],"The weather is beautiful");
        assert!(parts[1].starts_with("today, and"));
        assert_eq!(parts.join(" "),t);
        assert_eq!(chunks("Here is a short sentence.").len(),1);
    }
    #[test] fn preserve_onset(){
        let mut pcm=vec![0;2400*2];
        pcm.extend_from_slice(&(-25i16).to_le_bytes());
        trim_lead(&mut pcm,24000);
        assert_eq!(pcm.len(),(600+1)*2);
        let mut silent=vec![0;4800];
        trim_lead(&mut silent,24000);
        assert_eq!(silent.len(),4800);
    }
    #[test] fn preserve_tail(){
        let mut pcm=vec![0;4800];
        pcm[0]=100;
        trim_tail(&mut pcm,24000);
        assert_eq!(pcm.len(),(1080+1)*2);
        let mut silent=vec![0;4800];
        trim_tail(&mut silent,24000);
        assert_eq!(silent.len(),4800);
    }
    #[test] fn empty(){assert!(chunks("").is_empty());}
}
