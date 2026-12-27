use std::process::ExitCode;

use athanscribe_core::{ChunkConfig, probe_audio};

fn usage() -> ExitCode {
    eprintln!(
        "AthanScribe v{}\n\nUSAGE:\n  athanscribe-cli            print version\n  athanscribe-cli probe <audio-file>  probe an audio file with ffprobe",
        athanscribe_core::version()
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            println!("AthanScribe v{}", athanscribe_core::version());
            ExitCode::SUCCESS
        }
        [command, path] if command == "probe" => {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    eprintln!("failed to start async runtime: {err}");
                    return ExitCode::FAILURE;
                }
            };
            runtime.block_on(async {
                match probe_audio(std::path::Path::new(path), None).await {
                    Ok(probe) => {
                        println!(
                            "{}: {:.2}s, {} Hz, {} channel(s), format {}",
                            path,
                            probe.duration_ms as f64 / 1000.0,
                            probe.sample_rate,
                            probe.channels,
                            probe.format_name
                        );
                        match athanscribe_core::chunk_windows(
                            probe.duration_ms,
                            &ChunkConfig::default(),
                        ) {
                            Ok(chunks) => {
                                println!("{} chunk(s) at default 60s/2s settings", chunks.len());
                                ExitCode::SUCCESS
                            }
                            Err(err) => {
                                eprintln!("chunk planning failed: {err}");
                                ExitCode::FAILURE
                            }
                        }
                    }
                    Err(err) => {
                        eprintln!("probe failed: {err}");
                        ExitCode::FAILURE
                    }
                }
            })
        }
        _ => usage(),
    }
}
