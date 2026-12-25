use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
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

    // Generate runtime-dispatched x64 + AVX2 variants of native/rnn_optimized.c without duplicating weights.
    let rnn_orig = fs::read_to_string(&optimized_rnn).expect("read rnn_optimized.c");
    let rnn_x64_path = out_dir.join("rnn_opt_x64.c");
    let rnn_avx2_path = out_dir.join("rnn_opt_avx2.c");
    let rnn_dispatch_path = out_dir.join("rnn_dispatch.c");

    let rename_kernels = |src: &str, suffix: &str| {
        src.replace(
            "void compute_dense(",
            &format!("void compute_dense_{suffix}("),
        )
        .replace("void compute_gru(", &format!("void compute_gru_{suffix}("))
        .replace(
            "void compute_rnn(",
            &format!("void compute_rnn_{suffix}("),
        )
        .replace("compute_dense(", &format!("compute_dense_{suffix}("))
        .replace("compute_gru(", &format!("compute_gru_{suffix}("))
    };

    fs::write(&rnn_x64_path, rename_kernels(&rnn_orig, "x64")).expect("write rnn_opt_x64.c");
    fs::write(&rnn_avx2_path, rename_kernels(&rnn_orig, "avx2")).expect("write rnn_opt_avx2.c");

    let dispatch_c = r#"
#include "rnn.h"

void compute_rnn_x64(RNNState *rnn, float *gains, float *vad, const float *input);
void compute_rnn_avx2(RNNState *rnn, float *gains, float *vad, const float *input);

static void (*g_compute_rnn)(RNNState *, float *, float *, const float *) = compute_rnn_x64;

void rnnoise_enable_avx2(int enable) {
    g_compute_rnn = enable ? compute_rnn_avx2 : compute_rnn_x64;
}

void compute_rnn(RNNState *rnn, float *gains, float *vad, const float *input) {
    g_compute_rnn(rnn, gains, vad, input);
}
"#;
    fs::write(&rnn_dispatch_path, dispatch_c).expect("write rnn_dispatch.c");

    println!("cargo:rerun-if-changed={}", pitch_src.display());
    println!("cargo:rerun-if-changed={}", celt_lpc_src.display());
    println!("cargo:rerun-if-changed={}", optimized_rnn.display());
    println!("cargo:rerun-if-changed={}", rnnoise_include.display());

    // 1. Base x64 library (portable to all x86_64 CPUs)
    let mut base = cc::Build::new();
    base.include(&rnnoise_include)
        .include(&rnnoise_src)
        .define("RNNOISE_BUILD", None)
        .define("WIN32", None)
        .define("_USE_MATH_DEFINES", None)
        .warnings(false);

    if cfg!(target_env = "msvc") {
        base.flag("/O2").flag("/fp:precise");
    } else {
        base.flag("-O3").flag("-ffp-contract=off");
    }

    for src in [
        rnnoise_src.join("denoise.c"),
        rnnoise_src.join("rnn_data.c"),
        pitch_for_build,
        rnnoise_src.join("kiss_fft.c"),
        celt_lpc_for_build,
        rnn_x64_path,
        rnn_dispatch_path,
    ] {
        base.file(src);
    }
    base.compile("rnnoise_static");

    // 2. AVX2 kernel compiled separately (only invoked after runtime CPUID/OSXSAVE check)
    let mut avx2 = cc::Build::new();
    avx2.include(&rnnoise_include)
        .include(&rnnoise_src)
        .define("RNNOISE_BUILD", None)
        .define("WIN32", None)
        .define("_USE_MATH_DEFINES", None)
        .warnings(false)
        .file(&rnn_avx2_path);

    if cfg!(target_env = "msvc") {
        avx2.flag("/O2").flag("/fp:precise").flag("/arch:AVX2");
    } else {
        avx2.flag("-O3").flag("-ffp-contract=off").flag("-mavx2");
    }
    avx2.compile("rnnoise_avx2_kernel");
}
