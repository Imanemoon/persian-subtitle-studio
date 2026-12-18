//! Fake Tesseract for pipeline E2E tests. It never performs OCR; it writes
//! deterministic TXT/TSV files so the pipeline wiring can be tested without a
//! real video. Real OCR accuracy is covered by `hardsub::detect` tests with
//! bundled fixtures.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        std::process::exit(2);
    }
    let image = PathBuf::from(&args[1]);
    let output_base = PathBuf::from(&args[2]);
    record_invocation(&image);
    let mode = fs::read_to_string(exe_dir().join(".fake_tesseract_mode"))
        .unwrap_or_else(|_| "persian".into())
        .trim()
        .to_string();

    if mode == "fail" {
        std::process::exit(3);
    }

    let cluster = image
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('c'))
        .and_then(|rest| rest.split('-').next())
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);

    let image_name = image
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    // تأیید سبک گروه: دو لحظهٔ متفاوت باید دو متن متفاوت بدهند.
    let quick_text = if mode == "persian" {
        if image_name.contains("quick0") {
            Some("سلام حالت چطوره")
        } else if image_name.contains("quick1") {
            Some("من خیلی خسته هستم")
        } else if image_name.contains("quick2") {
            Some("این آخرین صحنه است")
        } else if image_name.contains("quick3") {
            Some("باید فردا زود بیدار شویم")
        } else {
            None
        }
    } else {
        None
    };
    let text = if let Some(text) = quick_text {
        text
    } else {
        match mode.as_str() {
            "none" => "",
            "static" => "خیابان ولیعصر",
            "one-cluster" if cluster > 1 => "",
            "one-cluster" | "persian" => match cluster {
                0 | 1 => "سلام حالت چطوره",
                2 | 3 => "من خیلی خسته هستم",
                _ => "این آخرین صحنه است",
            },
            "low" => "سلام حالت چطوره",
            _ => "سلام حالت چطوره",
        }
    };
    let conf = if mode == "low" { 10.0 } else { 90.0 };

    let _ = fs::write(
        output_base.with_extension("txt"),
        if text.is_empty() {
            String::new()
        } else {
            format!("{text}\n")
        },
    );
    let mut tsv = String::from(
        "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n",
    );
    if !text.is_empty() {
        tsv.push_str(&format!(
            "4\t1\t1\t1\t1\t0\t100\t50\t700\t42\t-1\t\n\
             5\t1\t1\t1\t1\t1\t100\t50\t300\t42\t{conf}\t{text}\n"
        ));
    }
    let _ = fs::write(output_base.with_extension("tsv"), tsv);
}

fn exe_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// ثبت هر فراخوانی واقعی Tesseract تا تست‌ها بتوانند «رد شدن OCR» را ثابت کنند.
fn record_invocation(image: &Path) {
    let dir = exe_dir().join("ocr_calls");
    let _ = fs::create_dir_all(&dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let image_name = image
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("image")
        .replace(
            |c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_',
            "_",
        );
    let _ = fs::write(
        dir.join(format!(
            "ocr-{}-{nanos}-{image_name}.marker",
            std::process::id()
        )),
        b"1",
    );
}
