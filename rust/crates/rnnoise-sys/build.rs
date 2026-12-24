use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // Workspace is <repo>/rust; repo root is 3 levels up from crates/rnnoise-sys.
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("failed to locate repository root");

    let rnnoise_include = repo_root.join("vendor/rnnoise/include");
    let rnnoise_src = repo_root.join("vendor/rnnoise/src");
    let optimized_rnn = repo_root.join("native/rnn_optimized.c");

    let pitch_src = rnnoise_src.join("pitch.c");
    let pitch_for_build = if cfg!(target_env = "msvc") {
        // MSVC cl.exe does not support C99 VLAs in pitch.c; generate a clean _alloca copy in OUT_DIR
        // without mutating vendor/rnnoise.
        let orig = fs::read_to_string(&pitch_src).expect("read pitch.c");
        let patched = format!(
            "#include <malloc.h>\n{}",
            orig.replace(
                "opus_val16 x_lp4[len>>2];",
                "opus_val16 *x_lp4 = (opus_val16 *)_alloca((size_t)(len>>2) * sizeof(opus_val16));"
            )
            .replace(
                "opus_val16 y_lp4[lag>>2];",
                "opus_val16 *y_lp4 = (opus_val16 *)_alloca((size_t)(lag>>2) * sizeof(opus_val16));"
            )
            .replace(
                "opus_val32 xcorr[max_pitch>>1];",
                "opus_val32 *xcorr = (opus_val32 *)_alloca((size_t)(max_pitch>>1) * sizeof(opus_val32));"
            )
            .replace(
                "opus_val32 yy_lookup[maxperiod+1];",
                "opus_val32 *yy_lookup = (opus_val32 *)_alloca((size_t)(maxperiod+1) * sizeof(opus_val32));"
            )
        );
        let dst = out_dir.join("pitch_msvc.c");
        fs::write(&dst, patched).expect("write pitch_msvc.c");
        dst
    } else {
        pitch_src.clone()
    };

    let celt_lpc_src = rnnoise_src.join("celt_lpc.c");
    let celt_lpc_for_build = if cfg!(target_env = "msvc") {
        let orig = fs::read_to_string(&celt_lpc_src).expect("read celt_lpc.c");
        let patched = format!(
            "#include <malloc.h>\n{}",
            orig.replace(
                "opus_val16 rnum[ord];",
                "opus_val16 *rnum = (opus_val16 *)_alloca((size_t)(ord) * sizeof(opus_val16));"
            )
            .replace(
                "opus_val16 rden[ord];",
                "opus_val16 *rden = (opus_val16 *)_alloca((size_t)(ord) * sizeof(opus_val16));"
            )
            .replace(
                "opus_val16 y[N+ord];",
                "opus_val16 *y = (opus_val16 *)_alloca((size_t)(N+ord) * sizeof(opus_val16));"
            )
            .replace(
                "opus_val16 xx[n];",
                "opus_val16 *xx = (opus_val16 *)_alloca((size_t)(n) * sizeof(opus_val16));"
            )
        );
        let dst = out_dir.join("celt_lpc_msvc.c");
        fs::write(&dst, patched).expect("write celt_lpc_msvc.c");
        dst
    } else {
        celt_lpc_src.clone()
    };

    let sources = [
        rnnoise_src.join("denoise.c"),
        rnnoise_src.join("rnn_data.c"),
        pitch_for_build,
        rnnoise_src.join("kiss_fft.c"),
        celt_lpc_for_build,
        optimized_rnn,
    ];

    println!("cargo:rerun-if-changed={}", pitch_src.display());
    println!("cargo:rerun-if-changed={}", celt_lpc_src.display());
    for src in &sources {
        println!("cargo:rerun-if-changed={}", src.display());
    }
    println!("cargo:rerun-if-changed={}", rnnoise_include.display());

    let mut build = cc::Build::new();
    build
        .include(&rnnoise_include)
        .include(&rnnoise_src)
        .define("RNNOISE_BUILD", None)
        .define("WIN32", None)
        .define("_USE_MATH_DEFINES", None)
        .warnings(false);

    if cfg!(target_env = "msvc") {
        build.flag("/O2").flag("/fp:precise");
        if std::env::var("RNNOISE_AVX2").as_deref() == Ok("1") {
            build.flag("/arch:AVX2");
        }
    } else {
        build.flag("-O3").flag("-ffp-contract=off");
    }

    for src in &sources {
        build.file(src);
    }

    build.compile("rnnoise_static");
}
