//! `stlr` command-line tool.
//!
//!   stlr build  PROJECT.json OUT.stlr [-v]
//!   stlr info   FILE.stlr
//!   stlr frame  FILE.stlr SECONDS OUT.png
//!   stlr to-mp4 FILE.stlr OUT.mp4 [--crf 23] [--vfr] [--profile high|main|baseline] [--threads N] [--ffmpeg PATH]
//!
//! `to-mp4` draws every distinct frame once (on all cores), pipes raw frames into ffmpeg (H.264), and copies audio
//! tracks unchanged. Subtitle tracks become MP4 text tracks.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};

use stlr_decode::stlr_format::Timeline;
use stlr_decode::{Decoder, Renderer, Rgb};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
type FileDecoder = Decoder<File>;

const USAGE: &str = "usage:
  stlr build  PROJECT.json OUT.stlr [-v]  (format: docs/PROJECT.md; -v logs what each step costs)
  stlr info   FILE.stlr
  stlr frame  FILE.stlr SECONDS OUT.png
  stlr to-mp4 FILE.stlr OUT.mp4 [--crf 23] [--vfr] [--profile high|main|baseline] [--threads N] [--ffmpeg PATH]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("build") if args.len() == 3 || (args.len() == 4 && args[3] == "-v") => {
            if args.len() == 4 {
                std::env::set_var("STLR_VERBOSE", "1");
            }
            build(&args[1], &args[2])
        }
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

fn build(project: &str, out: &str) -> Res<()> {
    let started = std::time::Instant::now();
    let b = stlr_encode::project::load(project)?;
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
fn track_inputs(d: &mut FileDecoder, dir: &Path) -> Res<(Vec<String>, Vec<String>, Vec<String>)> {
    let t: Timeline = d.timeline().clone();
    let (mut inputs, mut maps, mut meta) = (Vec::new(), Vec::new(), Vec::new());
    let (mut n, mut subs, mut auds) = (1, 0, 0);
    for tr in &t.tracks {
        if tr.kind != "audio" && tr.kind != "subtitles" {
            continue;
        }
        let file = dir.join(format!("track{}.{}", tr.id, ext_for(&tr.mime)));
        std::fs::write(&file, d.track_data(tr.id)?)?;
        if tr.start != 0.0 {
            inputs.extend(["-itsoffset".into(), format!("{:.4}", tr.start)]);
        }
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
        std::fs::write(&file, srt)?;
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

fn to_mp4(path: &str, out: &str, opts: &[String]) -> Res<()> {
    let (mut crf, mut vfr, mut threads, mut profile) = (23u32, false, 0usize, "high".to_string());
    let mut ffmpeg = std::env::var("FFMPEG_PATH").unwrap_or_else(|_| "ffmpeg".into());
    let mut it = opts.iter();
    while let Some(o) = it.next() {
        match o.as_str() {
            "--crf" => crf = it.next().ok_or("--crf needs a value")?.parse()?,
            "--vfr" => vfr = true,
            "--profile" => profile = it.next().ok_or("--profile needs high, main or baseline")?.clone(),
            "--threads" => threads = it.next().ok_or("--threads needs a value")?.parse()?,
            "--ffmpeg" => ffmpeg = it.next().ok_or("--ffmpeg needs a path")?.clone(),
            _ => return Err(format!("unknown option {o}\n{USAGE}").into()),
        }
    }
    let mut d = open(path)?;
    let v = d.timeline().visual.clone();
    let [w, h] = v.canvas;
    let runs = d.runs();
    let dir = TempDir(std::env::temp_dir().join(format!("stlr-{}-{}", std::process::id(), runs.len())));
    std::fs::create_dir_all(&dir.0)?;
    let (inputs, maps, codecs) = track_inputs(&mut d, &dir.0)?;

    let filter = if vfr {
        "mpdecimate=hi=64:lo=64:frac=0,format=yuv420p"
    } else {
        "format=yuv420p"
    };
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
        .args(["-vf", filter]);
    if vfr {
        cmd.args(["-fps_mode", "vfr"]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-crf",
        &crf.to_string(),
        "-preset",
        "medium",
        "-profile:v",
        &profile, // x264 picks the level from the size and frame rate (4K needs 5.1, not a fixed 4.1)
    ]);
    cmd.args(&codecs)
        .args(["-movflags", "+faststart", "-t", &format!("{:.3}", v.dur), out]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {ffmpeg}: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no ffmpeg stdin")?;

    let threads = if threads == 0 {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    } else {
        threads
    };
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
        d.frame_count(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
