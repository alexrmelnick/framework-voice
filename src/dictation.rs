// SPDX-License-Identifier: MIT
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const FRAME: usize = 640; // 20 ms of 16 kHz mono signed PCM
const WINDOW: usize = 12 * 50;
const OVERLAP: usize = 50;

struct Segment {
    audio: Vec<u8>,
    overlaps: bool,
    draft: bool,
}

fn energy(frame: &[u8]) -> u64 {
    frame.chunks_exact(2).map(|p| {
        let v = i16::from_le_bytes([p[0],p[1]]) as i64;
        (v*v) as u64
    }).sum::<u64>() / (frame.len()/2).max(1) as u64
}

// Prefer a pause in the last 4 seconds. If speech never pauses, repeat
// one second in the next request and reconcile words at that seam.
fn split(audio: &[u8]) -> (usize, bool) {
    let levels: Vec<_> = audio.chunks_exact(FRAME).map(energy).collect();
    let mut best = (u64::MAX, 0);
    for (i, frames) in levels.windows(12).enumerate().skip(8*50) {
        let score = *frames.iter().max().unwrap();
        if score <= best.0 { best = (score, i+6); }
    }
    if best.0 <= 120*120 { (best.1*FRAME, false) }
    else { (audio.len(), true) }
}

fn capture(mut source: impl Read, send: mpsc::Sender<Segment>, pending: &AtomicBool) -> Result<()> {
    let mut audio = Vec::with_capacity(WINDOW*FRAME);
    let mut overlaps = false;
    let mut quiet = 0;
    let mut frame = [0u8; FRAME];
    loop {
        let count = source.read(&mut frame)?;
        if count == 0 { break }
        let previous = audio.len()/FRAME;
        audio.extend_from_slice(&frame[..count]);
        if audio.len()/FRAME > previous {
            let start = previous * FRAME;
            quiet = if energy(&audio[start..start+FRAME]) < 80*80 { quiet+1 } else { 0 };
        }
        // A pause finalizes a phrase, never the recording itself.
        if quiet >= 25 && audio.len() >= 3*50*FRAME {
            let next = audio.split_off(audio.len()/FRAME*FRAME);
            if send.send(Segment{audio, overlaps, draft:false}).is_err() { return Ok(()) }
            quiet = 0;
            overlaps = false;
            audio = next;
            continue;
        }
        // Only one speculative decode at a time. Always retain original audio
        // for the final decode, even if the preview cannot keep up.
        let frames = audio.len()/FRAME;
        if frames > previous && frames < WINDOW && frames % 100 == 0 &&
            quiet < 25 && !pending.swap(true, Ordering::AcqRel) {
            let end = frames*FRAME;
            if send.send(Segment{audio:audio[..end].to_vec(), overlaps, draft:true}).is_err() {
                return Ok(());
            }
        }
        if audio.len() >= WINDOW*FRAME {
            let (end, repeat) = split(&audio[..WINDOW*FRAME]);
            let next = audio[end - if repeat { OVERLAP*FRAME } else { 0 }..].to_vec();
            audio.truncate(end);
            if send.send(Segment{audio, overlaps, draft:false}).is_err() { return Ok(()) }
            audio = next;
            overlaps = repeat;
        }
    }
    audio.truncate(audio.len() & !1);
    if audio.len() > if overlaps { OVERLAP*FRAME } else { 0 } {
        let _ = send.send(Segment{audio, overlaps, draft:false});
    }
    Ok(())
}

fn merge(out: &mut String, words: &str, overlaps: bool) {
    let clean = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let next: Vec<_> = words.split_whitespace().collect();
    let skip = if overlaps {
        let prev: Vec<_> = out.split_whitespace().rev().take(12).collect();
        (1..=prev.len().min(next.len())).rev().find(|&n| {
            prev[..n].iter().rev().zip(&next[..n]).all(|(a,b)| clean(a)==clean(b))
        }).unwrap_or(0)
    } else { 0 };
    // A window ending mid-sentence often introduces a spurious period.
    if skip > 0 && skip < next.len() && out.ends_with('.') && !next[skip-1].ends_with('.') {
        out.pop();
    }
    for word in &next[skip..] {
        if !out.is_empty() { out.push(' '); }
        out.push_str(word);
    }
}

fn transcribe(engine: &mut Engine, segments: Receiver<Segment>, discard: &AtomicBool, pending: &AtomicBool, finished: &AtomicBool, mut preview: impl Write) -> Result<String> {
    let mut text = String::new();
    for segment in segments {
        if discard.load(Ordering::Acquire) { return Ok(String::new()) }
        let voiced = segment.audio.chunks(FRAME).any(|f| energy(f)>32*32);
        if !voiced || (segment.draft && finished.load(Ordering::Acquire)) {
            if segment.draft { pending.store(false, Ordering::Release); }
            continue;
        }
        let words = engine.request(b'd', &segment.audio)?;
        let decoded = String::from_utf8_lossy(&words);
        if segment.draft {
            pending.store(false, Ordering::Release);
        } else {
            merge(&mut text, &decoded, segment.overlaps);
        }
        if finished.load(Ordering::Acquire) { continue }
        let start = text.char_indices().rev().nth(159).map_or(0, |(i,_)| i);
        let mut visible = text[start..].to_owned();
        if segment.draft { merge(&mut visible, &decoded, segment.overlaps); }
        let start = visible.char_indices().rev().nth(159).map_or(0, |(i,_)| i);
        let _ = writeln!(preview, "{}", &visible[start..]);
    }
    Ok(text)
}

pub(super) fn record(engine: &mut Engine, stop: &Receiver<()>) -> Result<Option<String>> {
    let mut mic = Process(Command::new("pw-record")
        .args(["--raw","--rate=16000","--channels=1","--format=s16","-"])
        .stdout(Stdio::piped()).spawn()?);
    let source = mic.0.stdout.take().unwrap();
    let mut dialog = Process(Command::new("./listening").stdin(Stdio::piped()).spawn()?);
    let preview = dialog.0.stdin.take().unwrap();
    let (send, rx) = mpsc::channel();
    let discard = AtomicBool::new(false);
    let pending = AtomicBool::new(false);
    let finished = AtomicBool::new(false);
    thread::scope(|scope| {
        let reader = scope.spawn(|| capture(source, send, &pending));
        let worker = scope.spawn(|| transcribe(engine, rx, &discard, &pending, &finished, preview));
        let decision = (|| -> Result<bool> {
            loop {
                if let Some(status) = dialog.0.try_wait()? {
                    return match status.code() {
                        Some(0) => Ok(true), Some(1) => Ok(false),
                        _ => Err(error("recording dialog failed")),
                    };
                }
                if reader.is_finished() || worker.is_finished() {
                    return Err(error("unexpected end of audio"));
                }
                if stop.recv_timeout(Duration::from_millis(20)).is_ok() { return Ok(true) }
            }
        })();
        let keep = matches!(decision, Ok(true));
        discard.store(!keep, Ordering::Release);
        finished.store(true, Ordering::Release);
        drop(mic);
        drop(dialog);
        let read_result = reader.join().map_err(|_|error("audio reader"))?;
        let transcript = worker.join().map_err(|_|error("transcription worker"))??;
        decision?;
        read_result?;
        Ok(keep.then_some(transcript))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn segment(input: &[u8]) -> Vec<Segment> {
        let (tx,rx) = mpsc::channel();
        capture(input,tx,&AtomicBool::new(true)).unwrap();
        rx.into_iter().collect()
    }
    #[test]
    fn three_minutes_with_pauses() {
        let mut pcm = vec![0u8;180*50*FRAME];
        for (i,f) in pcm.chunks_mut(FRAME).enumerate() {
            if i%500 < 460 { f.fill(7); }
        }
        let parts=segment(&pcm);
        assert!(parts.len()>6);
        assert!(parts.iter().all(|p| !p.overlaps && p.audio.len()<=WINDOW*FRAME));
        assert_eq!(parts.into_iter().flat_map(|p|p.audio).collect::<Vec<_>>(),pcm);
    }
    #[test]
    fn continuous_speech_has_no_gaps() {
        let input=vec![4u8;97*50*FRAME+174];
        let parts=segment(&input);
        assert_eq!(parts.len(),9);
        assert_eq!(parts.iter().map(|p|p.audio.len()-if p.overlaps {OVERLAP*FRAME} else {0}).sum::<usize>(),input.len());
        let mut text="The next two words.".to_string();
        merge(&mut text,"Two words are repeated.",true);
        assert_eq!(text,"The next two words are repeated.");
    }
    #[test]
    fn pause_flushes_but_does_not_stop() {
        let mut input=vec![8;4*50*FRAME];
        input.extend(vec![0;30*FRAME]);
        input.extend(vec![9;2*50*FRAME]);
        let parts=segment(&input);
        assert_eq!(parts.len(),2);
        assert_eq!(parts[1].audio.last(),Some(&9));
    }
    #[test]
    fn draft_arrives_at_two_seconds_and_keeps_final_audio() {
        let input=vec![4;5*50*FRAME];
        let (tx,rx)=mpsc::channel();
        capture(&input[..],tx,&AtomicBool::new(false)).unwrap();
        let draft=rx.recv().unwrap();
        assert!(draft.draft);
        assert_eq!(draft.audio.len(),2*50*FRAME);
        let final_part=rx.recv().unwrap();
        assert!(!final_part.draft);
        assert_eq!(final_part.audio,input);
    }
    #[test]
    fn exact_window_does_not_repeat_tail() {
        assert_eq!(segment(&vec![9;WINDOW*FRAME]).len(),1);
    }
}
