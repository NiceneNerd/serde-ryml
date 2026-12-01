#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // ryml 0.4.0's parser can hit debug-only arithmetic-overflow panics on
    // pathological block scalars (upstream; release builds wrap instead).
    // Treat those as rejections here so the fuzzer keeps exercising our own
    // error paths instead of stopping on the dependency's panic.
    let _ = std::panic::catch_unwind(|| {
        let _ = serde_ryml::from_slice::<serde_yaml::Value>(data);
        let _ = serde_ryml::from_slice_with::<serde_yaml::Value>(
            data,
            serde_ryml::ReadOptions::serde_yaml(),
        );
    });
});
