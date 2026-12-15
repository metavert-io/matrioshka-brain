//! The artifact the Python trainer (`trainer/`) wrote from its committed
//! fixture: our scorer must reproduce LightGBM's own predictions, which are
//! the artifact's test vectors.

use std::fs;
use std::path::PathBuf;

use crate::artifact::{Format, MANIFEST_FILE, MODEL_FILE, Output, TEST_VECTORS_FILE, load};
use crate::{Link, LoadError, Model};

fn trainer_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer")
}

#[test]
fn trainer_fixture_matches_lightgbm() {
    let dir = trainer_dir().join("fixtures/model");
    // `load` runs every test vector through the model in manifest order and
    // through the model bound to the registry's offsets.
    let a = load(&dir, &mb_features::registry::index_of).unwrap();

    let expected = fs::read_to_string(trainer_dir().join("fixtures/expected_hash.txt")).unwrap();
    assert_eq!(
        a.hash_hex(),
        expected.split_whitespace().next().unwrap(),
        "trainer/fixtures/model does not match expected_hash.txt"
    );

    let m = a.manifest();
    assert_eq!(m.format, Format::Gbdt);
    assert_eq!(m.output, Output::Probability);
    let p = &m.provenance;
    let theta = p.threshold.expect("the trainer records θ");
    assert!(theta > 0.0 && theta < 1.0);
    assert!(p.libraries.contains_key("lightgbm"));
    assert_eq!(p.dataset_format.as_deref(), Some("mb-labels/1"));
    assert!(p.embargo_us.unwrap() > 0);

    let Model::Gbdt(g) = a.model() else {
        panic!("not a gbdt")
    };
    assert_eq!(g.link, Link::Sigmoid);
    assert!(g.roots.len() > 1);

    // Each row, explicitly, within the artifact's tolerance (LightGBM's
    // `predict` against our walk).
    let tv = a.test_vectors();
    assert!(tv.tolerance <= 1e-9);
    let mut full = vec![f64::NAN; mb_features::registry::N];
    let (mut nan_rows, mut all_nan) = (0, false);
    for (i, r) in tv.rows.iter().enumerate() {
        let got = a.model().score(&r.x);
        assert!(
            (got - r.y).abs() <= tv.tolerance,
            "row {i}: scorer {got}, LightGBM {}",
            r.y
        );
        full.fill(f64::NAN);
        for (&o, &v) in a.offsets().iter().zip(&r.x) {
            full[o] = v;
        }
        assert_eq!(a.score(&full).to_bits(), got.to_bits(), "row {i} bound");
        if r.x.iter().any(|v| v.is_nan()) {
            nan_rows += 1;
        }
        all_nan |= r.x.iter().all(|v| v.is_nan());
    }
    // Missing inputs are covered: each input missing in turn, and all of them.
    assert!(nan_rows > m.inputs.len(), "{nan_rows} rows with NaN");
    assert!(all_nan);
}

/// The vectors have teeth: a small change to one leaf of the trained forest,
/// or a NaN sent the other way at one node, fails the load.
#[test]
fn trainer_fixture_detects_a_changed_model() {
    let src = trainer_dir().join("fixtures/model");
    let a = load(&src, &mb_features::registry::index_of).unwrap();
    let Model::Gbdt(g) = a.model() else { panic!() };

    let flip_default = |g: &mut crate::Gbdt| {
        // Every node: some vector sends a NaN through at least one of them.
        for d in &mut g.default_left {
            *d = !*d;
        }
    };
    let nudge_leaves = |g: &mut crate::Gbdt| {
        for v in &mut g.leaf_value {
            *v += 1e-6;
        }
    };
    for change in [&flip_default as &dyn Fn(&mut crate::Gbdt), &nudge_leaves] {
        let mut changed = g.clone();
        change(&mut changed);
        let t = tempfile::tempdir().unwrap();
        for f in [MANIFEST_FILE, TEST_VECTORS_FILE] {
            fs::copy(src.join(f), t.path().join(f)).unwrap();
        }
        fs::write(
            t.path().join(MODEL_FILE),
            postcard::to_stdvec(&changed).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            load(t.path(), &mb_features::registry::index_of),
            Err(LoadError::Mismatch { .. })
        ));
    }
}
