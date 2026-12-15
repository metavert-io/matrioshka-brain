use std::fs;
use std::path::Path;

use super::models::{random_forest, small_forest};
use super::{Rng, same};
use crate::artifact::{
    Format, MANIFEST_FILE, MODEL_FILE, Output, Provenance, TEST_VECTORS_FILE, hash_files, load,
    write,
};
use crate::{
    Artifact, Linear, Link, LoadError, Manifest, MissingPolicy, Model, TestRow, TestVectors,
    WriteError, compile,
};

const NAN: f64 = f64::NAN;

/// A registry of 40 features where names map to scattered offsets, so a
/// model that ignored its offsets would read the wrong values.
fn registry(name: &str) -> Option<usize> {
    let i: usize = name.strip_prefix("f")?.parse().ok()?;
    (i < 40).then_some((i * 7) % 40)
}

const REG_WIDTH: usize = 40;

fn manifest(format: Format, inputs: &[&str]) -> Manifest {
    Manifest {
        contract: 1,
        name: "test-model".into(),
        format,
        inputs: inputs.iter().map(|s| s.to_string()).collect(),
        feature_set: "core".into(),
        registry_hash: "abc123".into(),
        output: Output::Score,
        latency_budget_ns: Some(500),
        expr: None,
        provenance: Provenance {
            dataset_hash: Some("d".into()),
            trainer: Some("unit-test".into()),
            commit: None,
            objective: Some("binary".into()),
            seed: Some("42".into()),
            ..Provenance::default()
        },
    }
}

fn vectors(model: &Model, xs: &[Vec<f64>]) -> TestVectors {
    TestVectors {
        rows: xs
            .iter()
            .map(|x| TestRow {
                x: x.clone(),
                y: model.score(x),
            })
            .collect(),
        tolerance: 1e-9,
    }
}

/// Scatter manifest-order inputs into a full registry vector.
fn scatter(a: &Artifact, x: &[f64]) -> Vec<f64> {
    let mut full = vec![123.0; REG_WIDTH]; // other features hold junk
    for (&o, &v) in a.offsets().iter().zip(x) {
        full[o] = v;
    }
    full
}

fn rows(r: &mut Rng, n: usize, width: usize) -> Vec<Vec<f64>> {
    (0..n)
        .map(|_| {
            (0..width)
                .map(|_| {
                    if r.below(6) == 0 {
                        NAN
                    } else {
                        r.range(-1.5, 1.5)
                    }
                })
                .collect()
        })
        .collect()
}

fn round_trip(dir: &Path, m: Manifest, model: Model, xs: &[Vec<f64>]) -> Artifact {
    let tv = vectors(&model, xs);
    let h = write(dir, &m, &model, &tv).unwrap();
    let a = load(dir, &registry).unwrap();
    assert_eq!(a.hash(), h);
    assert_eq!(a.manifest(), &m);
    assert_eq!(a.model(), &model);
    assert_eq!(a.test_vectors().rows.len(), xs.len());
    for x in xs {
        assert!(same(a.score(&scatter(&a, x)), model.score(x)));
    }
    a
}

#[test]
fn linear_round_trip() {
    let t = tempfile::tempdir().unwrap();
    let mut r = Rng::new(1);
    let inputs = ["f3", "f1", "f10", "f39"];
    let model = Model::Linear(Linear {
        inputs: vec![0, 1, 2, 3],
        weights: vec![0.5, -1.25, 3.0, 1e-3],
        bias: -0.1,
        missing: MissingPolicy::Zero,
        link: Link::Sigmoid,
    });
    let mut m = manifest(Format::Linear, &inputs);
    m.output = Output::Probability;
    let a = round_trip(t.path(), m, model, &rows(&mut r, 20, 4));
    assert_eq!(a.offsets(), [21, 7, 30, 33]);
    assert_eq!(a.hash_hex().len(), 64);
    let Model::Linear(b) = a.bound() else {
        panic!()
    };
    assert_eq!(b.inputs, [21, 7, 30, 33]);
}

#[test]
fn gbdt_round_trip() {
    let t = tempfile::tempdir().unwrap();
    let mut r = Rng::new(2);
    let forest = random_forest(&mut r, 10, 4, 5);
    let inputs = ["f0", "f2", "f4", "f6", "f8"];
    round_trip(
        t.path(),
        manifest(Format::Gbdt, &inputs),
        Model::Gbdt(forest),
        &rows(&mut r, 50, 5),
    );
}

#[test]
fn rules_round_trip() {
    let t = tempfile::tempdir().unwrap();
    let mut r = Rng::new(3);
    let inputs = ["f5", "f6", "f7"];
    let src = "f5 > 0 and coalesce(f6, 0) < 0.5 or missing(f7)";
    let p = compile(src, &|n: &str| inputs.iter().position(|i| *i == n)).unwrap();
    let mut m = manifest(Format::Rules, &inputs);
    m.expr = Some(src.into());
    let a = round_trip(t.path(), m, Model::Rules(p), &rows(&mut r, 30, 3));
    assert!(!t.path().join(MODEL_FILE).exists());
    let Model::Rules(b) = a.bound() else { panic!() };
    assert_eq!(b.offsets(), [35, 2, 9]);
}

#[test]
fn manifest_text_is_readable() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &vectors(&model, &[vec![0.0, 0.0]]),
    )
    .unwrap();
    let text = fs::read_to_string(t.path().join(MANIFEST_FILE)).unwrap();
    for line in [
        "contract = 1",
        "format = \"gbdt\"",
        "inputs = [\"f1\", \"f2\"]",
        "output = \"score\"",
        "latency_budget_ns = 500",
        "[provenance]",
        "seed = \"42\"",
    ] {
        assert!(text.contains(line), "{line} missing from\n{text}");
    }
}

#[test]
fn nan_round_trips_as_null() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Linear(Linear {
        inputs: vec![0, 1],
        weights: vec![1.0, 1.0],
        bias: 0.0,
        missing: MissingPolicy::Propagate,
        link: Link::Identity,
    });
    let xs = [vec![1.0, NAN], vec![1.0, 2.0]];
    let a = round_trip(
        t.path(),
        manifest(Format::Linear, &["f1", "f2"]),
        model,
        &xs,
    );
    assert!(a.test_vectors().rows[0].y.is_nan());
    let json = fs::read_to_string(t.path().join(TEST_VECTORS_FILE)).unwrap();
    assert!(json.contains("null"), "{json}");
}

#[test]
fn corrupted_test_vector_fails_at_its_row() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    let mut tv = vectors(
        &model,
        &[
            vec![0.0, 0.0],
            vec![2.0, 1.0],
            vec![2.0, -1.0],
            vec![NAN, 0.0],
        ],
    );
    tv.rows[2].y += 1e-6;
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap();
    match load(t.path(), &registry) {
        Err(LoadError::Mismatch {
            row,
            expected,
            got,
            tolerance,
        }) => {
            assert_eq!(row, 2);
            assert_eq!(got, 2.75);
            assert_eq!(expected, 2.75 + 1e-6);
            assert_eq!(tolerance, 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn within_tolerance_passes_and_nan_must_match() {
    let model = Model::Gbdt(small_forest());
    let t = tempfile::tempdir().unwrap();
    let mut tv = vectors(&model, &[vec![0.0, 0.0]]);
    tv.rows[0].y += 5e-10;
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap();
    load(t.path(), &registry).unwrap();

    let t = tempfile::tempdir().unwrap();
    let mut tv = vectors(&model, &[vec![0.0, 0.0]]);
    tv.rows[0].y = NAN;
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap();
    assert!(matches!(
        load(t.path(), &registry),
        Err(LoadError::Mismatch { row: 0, .. })
    ));
}

#[test]
fn unknown_feature_fails() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    let tv = vectors(&model, &[vec![0.0, 0.0]]);
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "nope"]),
        &model,
        &tv,
    )
    .unwrap();
    match load(t.path(), &registry) {
        Err(LoadError::UnknownFeature { name }) => assert_eq!(name, "nope"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn rule_names_must_be_listed_inputs() {
    let t = tempfile::tempdir().unwrap();
    // f9 is in the registry but not in the manifest's inputs.
    let src = "f5 > f9";
    let p = compile(src, &registry).unwrap();
    let mut m = manifest(Format::Rules, &["f5"]);
    m.expr = Some(src.into());
    let tv = TestVectors {
        rows: vec![TestRow {
            x: vec![1.0],
            y: 0.0,
        }],
        tolerance: 0.0,
    };
    write(t.path(), &m, &Model::Rules(p), &tv).unwrap();
    match load(t.path(), &registry) {
        Err(LoadError::Expr(e)) => {
            assert_eq!(e.pos, 5);
            assert!(e.message.contains("unknown feature 'f9'"));
        }
        other => panic!("{other:?}"),
    }
}

/// Fixed bytes for the hash pin: changing the hash scheme must be deliberate.
const PIN_MANIFEST: &str = r#"contract = 1
name = "pin"
format = "rules"
inputs = ["f1", "f2"]
feature_set = "core"
registry_hash = "0"
output = "score"
expr = "f1 > f2"
"#;
const PIN_VECTORS: &str =
    r#"{"rows": [{"x": [2, 1], "y": 1}, {"x": [null, 1], "y": 0}], "tolerance": 0}"#;
const PIN_HASH: &str = "4a8bb2a4391a858e217a75295c325996d6b82b6b90d0dae5f24cafcdf5cf46a9";

#[test]
fn hash_is_stable() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join(MANIFEST_FILE), PIN_MANIFEST).unwrap();
    fs::write(t.path().join(TEST_VECTORS_FILE), PIN_VECTORS).unwrap();
    let a = load(t.path(), &registry).unwrap();
    assert_eq!(a.hash_hex(), PIN_HASH);
    assert_eq!(
        a.hash(),
        hash_files(PIN_MANIFEST.as_bytes(), None, PIN_VECTORS.as_bytes())
    );
    assert_eq!(a.score(&scatter(&a, &[2.0, 1.0])), 1.0);

    // An absent model.bin differs from an empty one; any byte changes it.
    assert_ne!(
        a.hash(),
        hash_files(PIN_MANIFEST.as_bytes(), Some(&[]), PIN_VECTORS.as_bytes())
    );
    let edited = PIN_MANIFEST.replace("pin", "pim");
    assert_ne!(
        a.hash(),
        hash_files(edited.as_bytes(), None, PIN_VECTORS.as_bytes())
    );
    // Moving bytes between files changes it.
    assert_ne!(
        hash_files(b"ab", Some(b"c"), b"d"),
        hash_files(b"a", Some(b"bc"), b"d")
    );

    // The same artifact written twice hashes the same.
    let model = Model::Gbdt(small_forest());
    let tv = vectors(&model, &[vec![0.0, 1.0]]);
    let m = manifest(Format::Gbdt, &["f1", "f2"]);
    let (t1, t2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let h1 = write(t1.path(), &m, &model, &tv).unwrap();
    let h2 = write(t2.path(), &m, &model, &tv).unwrap();
    assert_eq!(h1, h2);
    assert_eq!(load(t1.path(), &registry).unwrap().hash(), h1);
}

#[test]
fn write_never_overwrites() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    let tv = vectors(&model, &[vec![0.0, 0.0]]);
    let m = manifest(Format::Gbdt, &["f1", "f2"]);
    write(t.path(), &m, &model, &tv).unwrap();
    assert!(matches!(
        write(t.path(), &m, &model, &tv),
        Err(WriteError::Io { .. })
    ));
}

#[test]
fn write_checks_its_inputs() {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    let tv = vectors(&model, &[vec![0.0, 0.0]]);
    let e = write(
        t.path(),
        &manifest(Format::Linear, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap_err();
    assert!(e.to_string().contains("does not match"), "{e}");
    let mut bad = tv.clone();
    bad.rows[0].x[0] = f64::INFINITY;
    let e = write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &bad,
    )
    .unwrap_err();
    assert!(e.to_string().contains("infinity"), "{e}");
    let p = compile("f1", &registry).unwrap();
    let mut m = manifest(Format::Rules, &["f1"]);
    m.expr = Some("f2".into());
    let e = write(t.path(), &m, &Model::Rules(p), &tv).unwrap_err();
    assert!(e.to_string().contains("differs"), "{e}");
}

/// Writes a valid gbdt artifact, then lets `edit` change a file.
fn load_edited(edit: impl FnOnce(&Path)) -> Result<Artifact, LoadError> {
    let t = tempfile::tempdir().unwrap();
    let model = Model::Gbdt(small_forest());
    let tv = vectors(&model, &[vec![0.0, 0.0]]);
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap();
    edit(t.path());
    load(t.path(), &registry)
}

fn edit_manifest(dir: &Path, from: &str, to: &str) {
    let p = dir.join(MANIFEST_FILE);
    let s = fs::read_to_string(&p).unwrap();
    assert!(s.contains(from), "{s}");
    fs::write(&p, s.replacen(from, to, 1)).unwrap();
}

#[test]
fn invalid_artifacts_fail() {
    let msg = |r: Result<Artifact, LoadError>| r.unwrap_err().to_string();
    assert!(load_edited(|_| {}).is_ok());
    assert!(
        msg(load_edited(|d| edit_manifest(
            d,
            "contract = 1",
            "contract = 2"
        )))
        .contains("contract 2")
    );
    assert!(
        msg(load_edited(|d| edit_manifest(
            d,
            "contract = 1",
            "contract = 1\ncolour = \"red\""
        )))
        .contains("colour")
    );
    assert!(msg(load_edited(|d| edit_manifest(d, "\"f2\"", "\"f1\""))).contains("listed twice"));
    assert!(
        msg(load_edited(|d| edit_manifest(
            d,
            "format = \"gbdt\"",
            "format = \"forest\""
        )))
        .contains("forest")
    );
    assert!(
        msg(load_edited(|d| edit_manifest(
            d,
            "contract = 1",
            "contract = 1\nexpr = \"f1\""
        )))
        .contains("only allowed")
    );
    assert!(
        msg(load_edited(|d| edit_manifest(
            d,
            "inputs = [\"f1\", \"f2\"]",
            "inputs = [\"f1\"]"
        )))
        .contains("beyond the input width 1")
    );
    assert!(matches!(
        load_edited(|d| fs::remove_file(d.join(MODEL_FILE)).unwrap()),
        Err(LoadError::Invalid(m)) if m.contains("missing")
    ));
    assert!(matches!(
        load_edited(|d| fs::remove_file(d.join(TEST_VECTORS_FILE)).unwrap()),
        Err(LoadError::Io { .. })
    ));
    assert!(matches!(
        load_edited(|d| {
            let p = d.join(MODEL_FILE);
            let mut b = fs::read(&p).unwrap();
            b.push(0);
            fs::write(&p, b).unwrap();
        }),
        Err(LoadError::ModelDecode(m)) if m.contains("trailing")
    ));
    assert!(matches!(
        load_edited(|d| {
            let p = d.join(MODEL_FILE);
            let b = fs::read(&p).unwrap();
            fs::write(&p, &b[..b.len() / 2]).unwrap();
        }),
        Err(LoadError::ModelDecode(_))
    ));
    assert!(
        msg(load_edited(|d| fs::write(
            d.join(TEST_VECTORS_FILE),
            r#"{"rows": [], "tolerance": 0}"#
        )
        .unwrap()))
        .contains("no rows")
    );
    assert!(
        msg(load_edited(|d| fs::write(
            d.join(TEST_VECTORS_FILE),
            r#"{"rows": [{"x": [1], "y": 1}], "tolerance": 0}"#
        )
        .unwrap()))
        .contains("row 0 has 1 inputs")
    );
    assert!(
        msg(load_edited(|d| fs::write(
            d.join(TEST_VECTORS_FILE),
            r#"{"rows": [{"x": [0, 0], "y": 1.75}], "tolerance": -1}"#
        )
        .unwrap()))
        .contains("tolerance")
    );
    assert!(matches!(
        load_edited(|d| fs::write(d.join(TEST_VECTORS_FILE), "{").unwrap()),
        Err(LoadError::TestVectorsParse(_))
    ));
}

#[test]
fn rules_artifact_rejects_model_bin() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join(MANIFEST_FILE), PIN_MANIFEST).unwrap();
    fs::write(t.path().join(TEST_VECTORS_FILE), PIN_VECTORS).unwrap();
    fs::write(t.path().join(MODEL_FILE), b"x").unwrap();
    assert!(
        matches!(load(t.path(), &registry), Err(LoadError::Invalid(m)) if m.contains("no model.bin"))
    );
}

#[test]
fn test_vector_floats_parse_exactly() {
    // Values whose shortest decimal form is hard to parse; a one-ulp error
    // would put them on the other side of the threshold.
    let t = tempfile::tempdir().unwrap();
    let mut r = Rng::new(9);
    let mut f = small_forest();
    let xs: Vec<Vec<f64>> = (0..200)
        .map(|_| {
            vec![
                r.range(-1e-300, 1e300) * r.range(0.0, 1.0),
                r.range(-3.0, 3.0),
            ]
        })
        .collect();
    f.threshold[1] = xs[0][1];
    let model = Model::Gbdt(f);
    let mut tv = vectors(&model, &xs);
    tv.tolerance = 0.0;
    write(
        t.path(),
        &manifest(Format::Gbdt, &["f1", "f2"]),
        &model,
        &tv,
    )
    .unwrap();
    let a = load(t.path(), &registry).unwrap();
    for (row, x) in a.test_vectors().rows.iter().zip(&xs) {
        assert_eq!(row.x[0].to_bits(), x[0].to_bits());
        assert_eq!(row.x[1].to_bits(), x[1].to_bits());
    }
}
