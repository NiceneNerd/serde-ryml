#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for options in [serde_ryml::ReadOptions::default(), serde_ryml::ReadOptions::serde_yaml()] {
        if let Ok(value) = serde_ryml::from_slice_with::<serde_yaml::Value>(data, options) {
            let write = match options.profile {
                serde_ryml::Profile::Core => serde_ryml::WriteOptions::default(),
                serde_ryml::Profile::SerdeYaml => serde_ryml::WriteOptions::serde_yaml(),
            };
            // Composite (container) mapping keys are a documented non-goal and
            // fail with a structured error; skip those values.
            let Ok(encoded) = serde_ryml::to_vec_with(&value, write) else {
                continue;
            };
            let reparsed = serde_ryml::from_slice_with::<serde_yaml::Value>(&encoded, options)
                .expect("emitted YAML must parse");
            let reencoded = serde_ryml::to_vec_with(&reparsed, write)
                .expect("reparsed value must serialize");
            assert_eq!(encoded, reencoded);
        }
    }
});
