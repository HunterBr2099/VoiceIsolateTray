# Vendored RNNoise

Upstream: https://github.com/xiph/rnnoise

Version: classic RNNoise **v0.1**, commit **2cb77862b17c43eb78e4ed0531763f3e7854e49b**.
Downloaded from the upstream commit archive, without source modifications.
The trained weights are already in `src/rnn_data.c`; no model download at runtime.
License and original notices are retained in `rnnoise/COPYING` and the source files.

The classic model was selected deliberately for a small, reproducible, CPU-only baseline.
It is not the newest RNNoise model. Updating the model requires validating the native API,
noise/speech quality, delay alignment, performance, licenses and regression tests again.

`scripts/build-native.ps1` compiles only the six upstream library translation units.
No upstream examples, training tools or Python components are shipped in the executable.
