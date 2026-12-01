use criterion::Criterion;
use msyt::Msyt;
use serde_json::Value;

use crate::models::{self, Aamp, LocationRecord};
use crate::support::{
    Backend, bench_pair, bench_pair_for, bench_read, bench_stream, validate_pair,
    validate_pair_for, validate_read, validate_stream,
};

const WORKFLOW: &str = include_str!("fixtures/workflow.yml");
const OPENAPI: &str = include_str!("fixtures/openapi-petstore.yaml");
const MSYT_ARMOR: &str = include_str!("fixtures/application/ArmorHead.msyt");
const MSYT_GERUDO: &str = include_str!("fixtures/application/Gerudo_Ch_FindingValetta.msyt");
const BYML_LEVEL_SENSOR: &str = include_str!("fixtures/application/LevelSensor.yml");
const BYML_LOCATIONS: &str = include_str!("fixtures/application/MainFieldLocation.yml");
const AAMP_TEST: &str = include_str!("fixtures/application/aamp-test.yml");

const RECORD_COUNT: usize = 5_000;
const STREAM_COUNT: usize = 1_000;
const TEXT_COUNT: usize = 512;
const MSYT_BACKENDS: [Backend; 5] = [
    Backend::SerdeRymlSerdeYaml,
    Backend::SerdeNorway,
    Backend::SerdeSaphyr,
    Backend::YamlSerde,
    Backend::SerdeYamlNg,
];

#[allow(dead_code)]
pub fn validate_all() {
    validate_pair("config", models::CONFIG_YAML, &models::config());
    validate_pair(
        "workflow",
        WORKFLOW,
        &serde_norway::from_str::<Value>(WORKFLOW).unwrap(),
    );
    validate_pair(
        "openapi",
        OPENAPI,
        &serde_norway::from_str::<Value>(OPENAPI).unwrap(),
    );

    let records = models::records(RECORD_COUNT);
    let records_yaml = models::records_yaml(&records);
    validate_pair("records", &records_yaml, &records);

    let documents = models::text_documents(TEXT_COUNT);
    let text_yaml = models::text_yaml(&documents);
    validate_pair("text", &text_yaml, &documents);

    let stream_records = models::records(STREAM_COUNT);
    let stream_yaml = models::stream_yaml(&stream_records);
    validate_stream("stream-records", &stream_yaml, &stream_records);

    validate_pair_for(
        "application/msyt-armor-head",
        MSYT_ARMOR,
        &serde_norway::from_str::<Msyt>(MSYT_ARMOR).unwrap(),
        &MSYT_BACKENDS,
    );
    validate_pair_for(
        "application/msyt-gerudo",
        MSYT_GERUDO,
        &serde_norway::from_str::<Msyt>(MSYT_GERUDO).unwrap(),
        &MSYT_BACKENDS,
    );
    validate_pair(
        "application/byml-level-sensor",
        BYML_LEVEL_SENSOR,
        &serde_norway::from_str::<Value>(BYML_LEVEL_SENSOR).unwrap(),
    );
    validate_pair(
        "application/byml-main-field-location",
        BYML_LOCATIONS,
        &serde_norway::from_str::<Vec<LocationRecord>>(BYML_LOCATIONS).unwrap(),
    );
    validate_read(
        "application/aamp",
        AAMP_TEST,
        &serde_norway::from_str::<Aamp>(AAMP_TEST).unwrap(),
    );
}

pub fn run(criterion: &mut Criterion) {
    bench_pair(criterion, "config", models::CONFIG_YAML, &models::config());
    bench_pair(
        criterion,
        "workflow",
        WORKFLOW,
        &serde_norway::from_str::<Value>(WORKFLOW).unwrap(),
    );
    bench_pair(
        criterion,
        "openapi",
        OPENAPI,
        &serde_norway::from_str::<Value>(OPENAPI).unwrap(),
    );

    let records = models::records(RECORD_COUNT);
    let records_yaml = models::records_yaml(&records);
    bench_pair(criterion, "records", &records_yaml, &records);

    let documents = models::text_documents(TEXT_COUNT);
    let text_yaml = models::text_yaml(&documents);
    bench_pair(criterion, "text", &text_yaml, &documents);

    let stream_records = models::records(STREAM_COUNT);
    let stream_yaml = models::stream_yaml(&stream_records);
    bench_stream(
        criterion,
        "stream-records/deserialize",
        &stream_yaml,
        &stream_records,
    );

    bench_pair_for(
        criterion,
        "application/msyt-armor-head",
        MSYT_ARMOR,
        &serde_norway::from_str::<Msyt>(MSYT_ARMOR).unwrap(),
        &MSYT_BACKENDS,
    );
    bench_pair_for(
        criterion,
        "application/msyt-gerudo",
        MSYT_GERUDO,
        &serde_norway::from_str::<Msyt>(MSYT_GERUDO).unwrap(),
        &MSYT_BACKENDS,
    );
    bench_pair(
        criterion,
        "application/byml-level-sensor",
        BYML_LEVEL_SENSOR,
        &serde_norway::from_str::<Value>(BYML_LEVEL_SENSOR).unwrap(),
    );
    bench_pair(
        criterion,
        "application/byml-main-field-location",
        BYML_LOCATIONS,
        &serde_norway::from_str::<Vec<LocationRecord>>(BYML_LOCATIONS).unwrap(),
    );
    bench_read::<Aamp>(
        criterion,
        "application/aamp/deserialize",
        AAMP_TEST,
        &serde_norway::from_str::<Aamp>(AAMP_TEST).unwrap(),
    );
}
