use std::fmt::Debug;
use std::hint::black_box;

use criterion::{Criterion, Throughput};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Clone, Copy, Debug)]
pub enum Backend {
    SerdeRymlCore,
    SerdeRymlSerdeYaml,
    SerdeNorway,
    SerdeSaphyr,
    YamlSerde,
    SerdeYamlNg,
}

impl Backend {
    pub const ALL: [Self; 6] = [
        Self::SerdeRymlCore,
        Self::SerdeRymlSerdeYaml,
        Self::SerdeNorway,
        Self::SerdeSaphyr,
        Self::YamlSerde,
        Self::SerdeYamlNg,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::SerdeRymlCore => "serde-ryml/core",
            Self::SerdeRymlSerdeYaml => "serde-ryml/serde-yaml",
            Self::SerdeNorway => "serde_norway",
            Self::SerdeSaphyr => "serde_saphyr",
            Self::YamlSerde => "yaml_serde",
            Self::SerdeYamlNg => "serde_yaml_ng",
        }
    }

    pub fn deserialize<T: DeserializeOwned>(self, input: &str) -> T {
        match self {
            Self::SerdeRymlCore => serde_ryml::from_str(input).expect("serde-ryml Core read"),
            Self::SerdeRymlSerdeYaml => {
                serde_ryml::from_str_with(input, serde_ryml::ReadOptions::serde_yaml())
                    .expect("serde-ryml SerdeYaml read")
            }
            Self::SerdeNorway => serde_norway::from_str(input).expect("serde_norway read"),
            Self::SerdeSaphyr => serde_saphyr::from_str(input).expect("serde_saphyr read"),
            Self::YamlSerde => yaml_serde::from_str(input).expect("yaml_serde read"),
            Self::SerdeYamlNg => serde_yaml_ng::from_str(input).expect("serde_yaml_ng read"),
        }
    }

    pub fn serialize<T: Serialize>(self, value: &T) -> String {
        match self {
            Self::SerdeRymlCore => serde_ryml::to_string(value).expect("serde-ryml Core write"),
            Self::SerdeRymlSerdeYaml => {
                serde_ryml::to_string_with(value, serde_ryml::WriteOptions::serde_yaml())
                    .expect("serde-ryml SerdeYaml write")
            }
            Self::SerdeNorway => serde_norway::to_string(value).expect("serde_norway write"),
            Self::SerdeSaphyr => serde_saphyr::to_string(value).expect("serde_saphyr write"),
            Self::YamlSerde => yaml_serde::to_string(value).expect("yaml_serde write"),
            Self::SerdeYamlNg => serde_yaml_ng::to_string(value).expect("serde_yaml_ng write"),
        }
    }

    pub fn deserialize_stream<T: DeserializeOwned>(self, input: &str) -> Vec<T> {
        match self {
            Self::SerdeRymlCore => {
                serde_ryml::from_str_stream(input).expect("serde-ryml Core stream")
            }
            Self::SerdeRymlSerdeYaml => {
                serde_ryml::from_str_stream_with(input, serde_ryml::ReadOptions::serde_yaml())
                    .expect("serde-ryml SerdeYaml stream")
            }
            Self::SerdeNorway => serde_norway::Deserializer::from_str(input)
                .map(|document| T::deserialize(document).expect("serde_norway stream document"))
                .collect(),
            Self::SerdeSaphyr => serde_saphyr::from_multiple(input).expect("serde_saphyr stream"),
            Self::YamlSerde => yaml_serde::Deserializer::from_str(input)
                .map(|document| T::deserialize(document).expect("yaml_serde stream document"))
                .collect(),
            Self::SerdeYamlNg => serde_yaml_ng::Deserializer::from_str(input)
                .map(|document| T::deserialize(document).expect("serde_yaml_ng stream document"))
                .collect(),
        }
    }
}

#[allow(dead_code)]
pub fn validate_pair<T>(name: &str, input: &str, expected: &T)
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    validate_pair_for(name, input, expected, &Backend::ALL);
}

pub fn validate_pair_for<T>(name: &str, input: &str, expected: &T, backends: &[Backend])
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    eprintln!("validating {name}");
    for &backend in backends {
        let actual = backend.deserialize::<T>(input);
        assert_eq!(
            &actual,
            expected,
            "{} read mismatch for {name}",
            backend.name()
        );

        let encoded = backend.serialize(expected);
        if std::env::var_os("SERDE_RYML_BENCH_SIZES").is_some() {
            eprintln!("SIZE\t{name}\t{}\t{}", backend.name(), encoded.len());
        }
        let reparsed = backend.deserialize::<T>(&encoded);
        assert_eq!(
            &reparsed,
            expected,
            "{} self round-trip mismatch for {name}",
            backend.name()
        );

        let independent: T = serde_norway::from_str(&encoded)
            .or_else(|_| {
                serde_norway::with::singleton_map_recursive::deserialize(
                    serde_norway::Deserializer::from_str(&encoded),
                )
            })
            .unwrap_or_else(|error| {
                panic!(
                    "serde_norway rejected {} output for {name}: {error}",
                    backend.name()
                )
            });
        assert_eq!(
            &independent,
            expected,
            "independent read mismatch for {} output for {name}",
            backend.name()
        );
    }
}

pub fn validate_read<T>(name: &str, input: &str, expected: &T)
where
    T: DeserializeOwned + PartialEq + Debug,
{
    eprintln!("validating {name}");
    for backend in Backend::ALL {
        let actual = backend.deserialize::<T>(input);
        assert_eq!(
            &actual,
            expected,
            "{} read mismatch for {name}",
            backend.name()
        );
    }
}

pub fn validate_stream<T>(name: &str, input: &str, expected: &[T])
where
    T: DeserializeOwned + PartialEq + Debug,
{
    eprintln!("validating {name}");
    for backend in Backend::ALL {
        let actual = backend.deserialize_stream::<T>(input);
        assert_eq!(
            actual,
            expected,
            "{} stream mismatch for {name}",
            backend.name()
        );
    }
}

pub fn bench_pair<T>(criterion: &mut Criterion, name: &str, input: &str, expected: &T)
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    bench_pair_for(criterion, name, input, expected, &Backend::ALL);
}

pub fn bench_pair_for<T>(
    criterion: &mut Criterion,
    name: &str,
    input: &str,
    expected: &T,
    backends: &[Backend],
) where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    validate_pair_for(name, input, expected, backends);

    let mut group = criterion.benchmark_group(format!("{name}/deserialize"));
    group.throughput(Throughput::Bytes(input.len() as u64));
    for &backend in backends {
        group.bench_function(backend.name(), |bencher| {
            bencher.iter(|| black_box(backend.deserialize::<T>(black_box(input))));
        });
    }
    group.finish();

    let mut group = criterion.benchmark_group(format!("{name}/serialize"));
    for &backend in backends {
        let encoded = backend.serialize(expected);
        group.throughput(Throughput::Bytes(encoded.len() as u64));
        group.bench_function(backend.name(), |bencher| {
            bencher.iter(|| black_box(backend.serialize(black_box(expected))));
        });
    }
    group.finish();
}

pub fn bench_read<T>(criterion: &mut Criterion, name: &str, input: &str, expected: &T)
where
    T: DeserializeOwned + PartialEq + Debug,
{
    validate_read(name, input, expected);
    bench_read_unchecked::<T>(criterion, name, input);
}

fn bench_read_unchecked<T>(criterion: &mut Criterion, name: &str, input: &str)
where
    T: DeserializeOwned,
{
    let mut group = criterion.benchmark_group(name);
    group.throughput(Throughput::Bytes(input.len() as u64));
    for backend in Backend::ALL {
        group.bench_function(backend.name(), |bencher| {
            bencher.iter(|| black_box(backend.deserialize::<T>(black_box(input))));
        });
    }
    group.finish();
}

pub fn bench_stream<T>(criterion: &mut Criterion, name: &str, input: &str, expected: &[T])
where
    T: DeserializeOwned + PartialEq + Debug,
{
    validate_stream(name, input, expected);
    let mut group = criterion.benchmark_group(name);
    group.throughput(Throughput::Bytes(input.len() as u64));
    for backend in Backend::ALL {
        group.bench_function(backend.name(), |bencher| {
            bencher.iter(|| black_box(backend.deserialize_stream::<T>(black_box(input))));
        });
    }
    group.finish();
}
