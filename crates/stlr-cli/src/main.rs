//! `stlr` command-line tool.
//!
//!   stlr build  PROJECT.json OUT.stlr [-v] [--threads N]
//!   stlr info   FILE.stlr
//!   stlr frame  FILE.stlr SECONDS OUT.png
//!   stlr to-mp4 FILE.stlr OUT.mp4 [--crf 23] [--vfr] [--profile high|main|baseline] [--preset medium]
//!               [--scale WxH] [--from S] [--to S] [--threads N] [--ffmpeg PATH]
//!
//! `to-mp4` draws every distinct frame once (on half the cores unless `--threads` says otherwise), pipes raw frames into ffmpeg (H.264), and copies audio
//! tracks unchanged. Subtitle tracks become MP4 text tracks. `--from`/`--to` export part of the video and draw only those frames.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};

use stlr_decode::stlr_format::Timeline;
use stlr_decode::{Decoder, Renderer, Rgb, Run};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
type FileDecoder = Decoder<File>;

const USAGE: &str = "usage:
  stlr build  PROJECT.json OUT.stlr [-v] [--threads N]  (format: docs/PROJECT.md; -v logs what each step costs)
  stlr info   FILE.stlr
  stlr frame  FILE.stlr SECONDS OUT.png
  stlr to-mp4 FILE.stlr OUT.mp4 [--crf 23] [--vfr] [--profile high|main|baseline] [--preset medium]
              [--scale WxH] [--from S] [--to S] [--threads N] [--ffmpeg PATH]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("build") if args.len() >= 3 => build(&args[1], &args[2], &args[3..]),
        Some("info") if args.len() == 2 => info(&args[1]),
        Some("frame") if args.len() == 4 => frame(&args[1], &args[2], &args[3]),
        Some("to-mp4") if args.len() >= 3 => to_mp4(&args[1], &args[2], &args[3..]),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("stlr: {e}");
        std::process::exit(1);
    }
}

fn open(path: &str) -> Res<FileDecoder> {
    Ok(Decoder::open(File::open(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))?)
}

fn build(project: &str, out: &str, opts: &[String]) -> Res<()> {
    let mut threads = 0usize; // 0 = half the cores
    let mut it = opts.iter();
    while let Some(o) = it.next() {
        match o.as_str() {
            "-v" => std::env::set_var("STLR_VERBOSE", "1"),
            "--threads" => threads = it.next().ok_or("--threads needs a value")?.parse()?,
            _ => return Err(format!("unknown option {o}\n{USAGE}").into()),
        }
    }
    let started = std::time::Instant::now();
    let b = stlr_encode::project::load_with_threads(project, threads)?;
    let st = b.stats;
    let size = b.write_file(out)?;
    eprintln!(
        "{out}: {size} bytes, {} pictures stored for {} uses ({} near-duplicates merged) in {:.1} s",
        st.stored,
        st.references,
        st.near_duplicates,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

fn info(path: &str) -> Res<()> {
    let d = open(path)?;
    let (r, t) = (d.reader(), d.timeline());
    let [w, h] = t.visual.canvas;
    println!(
        "{path}: STLR v{} tier {}, {w}x{h} @ {} fps, {:.2} s, {} scenes, {} distinct frames of {}",
        r.version(),
        r.tier(),
        t.visual.fps,
        t.visual.dur,
        t.visual.scenes.len(),
        d.runs_iter().count(),
        d.frame_count()
    );
    for e in r.entries() {
        println!("  #{:<5} {:<5} {:>10} bytes", e.id, e.kind, e.len);
    }
    for tr in &t.tracks {
        let lang = tr.lang.as_deref().unwrap_or("-");
        println!(
            "  track #{}: {} {} lang {lang} start {} s",
            tr.id, tr.kind, tr.mime, tr.start
        );
    }
    Ok(())
}

fn write_png(img: &Rgb, out: &str) -> Res<()> {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(out)?), img.width, img.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&img.pixels)?;
    Ok(())
}

fn frame(path: &str, t: &str, out: &str) -> Res<()> {
    let mut d = open(path)?;
    let img = Renderer::new().render(&mut d, t.parse()?)?;
    write_png(&img, out)
}

fn ext_for(mime: &str) -> &'static str {
    let m = mime.split(';').next().unwrap_or("").trim();
    match m {
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/aac" => "aac",
        "audio/ogg" | "audio/opus" => "ogg",
        "audio/flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "text/vtt" => "vtt",
        "application/x-subrip" | "text/srt" => "srt",
        "text/x-ssa" | "text/x-ass" => "ass",
        _ => "bin",
    }
}

/// MP4 stores ISO 639-2 codes; tracks use BCP 47 ("en", "en-US"). Common languages are converted, others pass through.
fn mp4_lang(tag: &str) -> String {
    let base = tag.split(['-', '_']).next().unwrap_or(tag).to_ascii_lowercase();
    let code = match base.as_str() {
        "en" => "eng",
        "hi" => "hin",
        "es" => "spa",
        "fr" => "fre",
        "de" => "ger",
        "it" => "ita",
        "pt" => "por",
        "ru" => "rus",
        "ja" => "jpn",
        "zh" => "chi",
        "ko" => "kor",
        "ar" => "ara",
        "bn" => "ben",
        "ta" => "tam",
        "te" => "tel",
        "mr" => "mar",
        "gu" => "guj",
        "ur" => "urd",
        "nl" => "dut",
        "tr" => "tur",
        "pa" => "pan",
        "kn" => "kan",
        "ml" => "mal",
        "id" => "ind",
        "vi" => "vie",
        "th" => "tha",
        "pl" => "pol",
        "uk" => "ukr",
        other => other,
    };
    code.to_string()
}

fn srt_time(s: f64) -> String {
    let ms = (s * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Audio and subtitle inputs for ffmpeg: (args before the video input list, map args, codec args).
/// Places a track that starts at `at` seconds on an MP4 that starts at `from` (--from): later tracks are delayed,
/// earlier ones are cut at the front.
fn place(inputs: &mut Vec<String>, at: f64, from: f64) {
    let off = at - from;
    if off > 0.0 {
        inputs.extend(["-itsoffset".into(), format!("{off:.4}")]);
    } else if off < 0.0 {
        inputs.extend(["-ss".into(), format!("{:.4}", -off)]);
    }
}

/// Moves every cue of a WebVTT or SRT text by `by` seconds. A cue that ends at or before 0 is dropped, and one that
/// starts before 0 starts at 0. ffmpeg cannot do this for --from: it moves the whole track so its first cue starts at 0.
fn shift_cues(text: &str, by: f64) -> String {
    if by == 0.0 {
        return text.to_string();
    }
    let time = |t: &str| -> Option<f64> {
        t.replace(',', ".")
            .split(':')
            .try_fold(0.0, |acc, p| Some(acc * 60.0 + p.parse::<f64>().ok()?))
    };
    let mut out = String::new();
    for block in text
        .replace("\r\n", "\n")
        .split("\n\n")
        .filter(|b| !b.trim().is_empty())
    {
        let mut lines: Vec<String> = block.lines().map(str::to_string).collect();
        if let Some(i) = lines.iter().position(|l| l.contains("-->")) {
            let parts: Vec<&str> = lines[i].split_whitespace().collect();
            if let (Some(a), Some(b)) = (parts.first().and_then(|t| time(t)), parts.get(2).and_then(|t| time(t))) {
                let (a, b) = ((a + by).max(0.0), b + by);
                if b <= 0.0 {
                    continue;
                }
                let fmt = |s: f64| {
                    if parts[0].contains(',') {
                        srt_time(s)
                    } else {
                        srt_time(s).replace(',', ".")
                    }
                };
                lines[i] = [fmt(a), "-->".into(), fmt(b)]
                    .into_iter()
                    .chain(parts[3..].iter().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        out += &lines.join("\n");
        out += "\n\n";
    }
    out
}

fn track_inputs(d: &mut FileDecoder, dir: &Path, from: f64) -> Res<(Vec<String>, Vec<String>, Vec<String>)> {
    let t: Timeline = d.timeline().clone();
    let (mut inputs, mut maps, mut meta) = (Vec::new(), Vec::new(), Vec::new());
    let (mut n, mut subs, mut auds) = (1, 0, 0);
    for tr in &t.tracks {
        if tr.kind != "audio" && tr.kind != "subtitles" {
            continue;
        }
        let file = dir.join(format!("track{}.{}", tr.id, ext_for(&tr.mime)));
        let mut data = d.track_data(tr.id)?;
        if tr.kind == "subtitles" && from > 0.0 {
            data = shift_cues(&String::from_utf8_lossy(&data), tr.start - from).into_bytes();
        } else {
            place(&mut inputs, tr.start, from);
        }
        std::fs::write(&file, data)?;
        inputs.extend(["-i".into(), file.display().to_string()]);
        if tr.kind == "audio" {
            maps.extend(["-map".into(), format!("{n}:a")]);
            meta.extend(stream_meta(&format!("a:{auds}"), tr));
            auds += 1;
        } else {
            maps.extend(["-map".into(), format!("{n}:s")]);
            meta.extend(stream_meta(&format!("s:{subs}"), tr));
            subs += 1;
        }
        n += 1;
    }
    // prototype (version 1) files keep captions inline: export them as subtitle tracks too
    for c in t.legacy.iter().flat_map(|l| &l.captions) {
        let file = dir.join(format!("captions_{}.srt", c.lang));
        let mut srt = String::new();
        for (i, (a, b, text)) in c.cues.iter().enumerate() {
            srt += &format!("{}\n{} --> {}\n{}\n\n", i + 1, srt_time(*a), srt_time(*b), text);
        }
        std::fs::write(&file, shift_cues(&srt, -from))?;
        inputs.extend(["-i".into(), file.display().to_string()]);
        maps.extend(["-map".into(), format!("{n}:s")]);
        meta.extend([
            format!("-metadata:s:s:{subs}"),
            format!("language={}", mp4_lang(&c.lang)),
        ]);
        n += 1;
        subs += 1;
    }
    let mut codecs = vec!["-c:a".into(), "copy".into()];
    if subs > 0 {
        codecs.extend(["-c:s".into(), "mov_text".into()]);
    }
    codecs.extend(meta);
    Ok((inputs, maps, codecs))
}

/// Language, title and the default flag of one output stream (`spec` like "a:0").
fn stream_meta(spec: &str, tr: &stlr_decode::stlr_format::Track) -> Vec<String> {
    let mut m = vec![
        format!("-disposition:{spec}"),
        (if tr.default { "default" } else { "0" }).into(),
    ];
    if let Some(l) = &tr.lang {
        m.extend([format!("-metadata:s:{spec}"), format!("language={}", mp4_lang(l))]);
    }
    if let Some(t) = &tr.title {
        m.extend([format!("-metadata:s:{spec}"), format!("title={t}")]);
    }
    m
}

/// "1920x1080" -> [1920, 1080]. Both must be even: H.264 in yuv420p needs that.
fn parse_size(s: &str) -> Res<[u32; 2]> {
    let bad = || format!("--scale wants WIDTHxHEIGHT with even numbers, like 1920x1080, not {s}");
    let (w, h) = s.split_once('x').ok_or_else(bad)?;
    let (w, h): (u32, u32) = (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
    if w == 0 || h == 0 || w % 2 == 1 || h % 2 == 1 {
        return Err(bad().into());
    }
    Ok([w, h])
}

fn to_mp4(path: &str, out: &str, opts: &[String]) -> Res<()> {
    let (mut crf, mut vfr, mut threads, mut profile) = (23u32, false, 0usize, "high".to_string());
    let (mut preset, mut scale, mut from, mut to) = ("medium".to_string(), None, 0f64, None::<f64>);
    let mut ffmpeg = std::env::var("FFMPEG_PATH").unwrap_or_else(|_| "ffmpeg".into());
    let mut it = opts.iter();
    while let Some(o) = it.next() {
        match o.as_str() {
            "--crf" => crf = it.next().ok_or("--crf needs a value")?.parse()?,
            "--vfr" => vfr = true,
            "--profile" => profile = it.next().ok_or("--profile needs high, main or baseline")?.clone(),
            "--preset" => preset = it.next().ok_or("--preset needs slow, medium, fast...")?.clone(),
            "--scale" => scale = Some(parse_size(it.next().ok_or("--scale needs WIDTHxHEIGHT")?)?),
            "--from" => from = it.next().ok_or("--from needs seconds")?.parse()?,
            "--to" => to = Some(it.next().ok_or("--to needs seconds")?.parse()?),
            "--threads" => threads = it.next().ok_or("--threads needs a value")?.parse()?,
            "--ffmpeg" => ffmpeg = it.next().ok_or("--ffmpeg needs a path")?.clone(),
            _ => return Err(format!("unknown option {o}\n{USAGE}").into()),
        }
    }
    let threads = if threads == 0 {
        stlr_decode::default_threads()
    } else {
        threads
    };
    let mut d = open(path)?;
    let v = d.timeline().visual.clone();
    let [w, h] = v.canvas;
    // --from/--to: only the frames in [f0, f1) are drawn; audio and subtitles are cut by ffmpeg to match
    let n = d.frame_count();
    let f0 = (from * v.fps).round() as u64;
    let f1 = to.map_or(n, |t| ((t * v.fps).round() as u64).min(n));
    if from < 0.0 || f0 >= f1 {
        return Err("--from must be at least 0 and before --to and the end of the video".into());
    }
    let start = f0 as f64 / v.fps;
    let dur = to.map_or(v.dur, |t| t.min(v.dur)) - start;
    let runs: Vec<Run> = d
        .runs_iter()
        .filter_map(|r| {
            let (a, b) = (r.first.max(f0), (r.first + r.count).min(f1));
            (a < b).then_some(Run { first: a, count: b - a })
        })
        .collect();
    let dir = TempDir(std::env::temp_dir().join(format!("stlr-{}-{}", std::process::id(), runs.len())));
    std::fs::create_dir_all(&dir.0)?;
    let (inputs, maps, codecs) = track_inputs(&mut d, &dir.0, start)?;

    let mut filter = String::new();
    if vfr {
        filter += "mpdecimate=hi=64:lo=64:frac=0,";
    }
    if let Some([sw, sh]) = scale {
        filter += &format!("scale={sw}:{sh}:flags=lanczos,");
    }
    filter += "format=yuv420p";
    let mut cmd = Command::new(&ffmpeg);
    cmd.args([
        "-y",
        "-v",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        &format!("{w}x{h}"),
        "-r",
        &v.fps.to_string(),
    ]);
    cmd.args(["-i", "-"])
        .args(&inputs)
        .args(["-map", "0:v"])
        .args(&maps)
        .args(["-vf", &filter]);
    if vfr {
        cmd.args(["-fps_mode", "vfr"]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-crf",
        &crf.to_string(),
        "-preset",
        &preset,
        "-profile:v",
        &profile, // x264 picks the level from the size and frame rate (4K needs 5.1, not a fixed 4.1)
        "-threads",
        &threads.to_string(), // x264 uses all cores unless told
    ]);
    cmd.args(&codecs)
        .args(["-movflags", "+faststart", "-t", &format!("{dur:.3}"), out]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {ffmpeg}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no ffmpeg stdin")?;

    let threads = if runs.len() < 64 { 1 } else { threads };
    let budget = ((2usize << 30) / threads).max(64 << 20);
    let started = std::time::Instant::now();

    let (job_tx, job_rx) = mpsc::channel::<(usize, f64)>();
    let job_rx = Arc::new(Mutex::new(job_rx));
    let (res_tx, res_rx) = mpsc::channel::<(usize, Result<Rgb, String>)>();
    let mut workers = Vec::new();
    for _ in 0..threads {
        let (job_rx, res_tx, path) = (job_rx.clone(), res_tx.clone(), path.to_string());
        workers.push(std::thread::spawn(move || {
            let mut dec = match open(&path) {
                Ok(d) => d,
                Err(e) => return res_tx.send((usize::MAX, Err(e.to_string()))).unwrap_or(()),
            };
            let mut r = Renderer::with_budget(budget);
            if threads > 1 {
                r.set_threads(1); // frames are already spread over the cores
            }
            loop {
                let job = job_rx.lock().map(|rx| rx.recv());
                let Ok(Ok((i, t))) = job else { break };
                if res_tx
                    .send((i, r.render(&mut dec, t).map_err(|e| e.to_string())))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    drop(res_tx);

    let (mut sent, mut next) = (0usize, 0usize);
    let mut pending = BTreeMap::new();
    let in_flight = threads * 3;
    let write_result = (|| -> Res<()> {
        while next < runs.len() {
            while sent < runs.len() && sent < next + in_flight {
                job_tx.send((sent, (runs[sent].first as f64 + 0.5) / v.fps))?;
                sent += 1;
            }
            let (i, img) = res_rx.recv()?;
            if i == usize::MAX {
                return Err(img.err().unwrap_or_default().into());
            }
            pending.insert(i, img.map_err(|e| format!("frame {i}: {e}"))?);
            while let Some(img) = pending.remove(&next) {
                for _ in 0..runs[next].count {
                    stdin.write_all(&img.pixels)?;
                }
                next += 1;
            }
        }
        Ok(())
    })();
    drop(job_tx);
    drop(stdin);
    for w in workers {
        let _ = w.join();
    }
    let status = child.wait()?;
    write_result?;
    if !status.success() {
        return Err(format!("ffmpeg failed ({status})").into());
    }
    eprintln!(
        "{out}: {} distinct frames of {} drawn on {threads} thread(s) in {:.1} s",
        runs.len(),
        f1 - f0,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_cues_cuts_and_moves() {
        let vtt = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nGone\n\n1\n00:00:02.530 --> 00:00:05.029 align:start\nCut at the front\n\n00:05.479 --> 00:08.073\nMoved\n";
        let got = shift_cues(vtt, -3.0);
        assert_eq!(
            got,
            "WEBVTT\n\n1\n00:00:00.000 --> 00:00:02.029 align:start\nCut at the front\n\n00:00:02.479 --> 00:00:05.073\nMoved\n\n"
        );
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nLater\n";
        assert_eq!(shift_cues(srt, 1.5), "1\n00:00:02,500 --> 00:00:03,500\nLater\n\n");
        assert_eq!(parse_size("1280x720").unwrap(), [1280, 720]);
        assert!(parse_size("1281x720").is_err() && parse_size("1280").is_err() && parse_size("0x720").is_err());
    }
}
