//! The sun's ray traced shadows cut leaves out of their cards. Each quality and each kind of tile is a program of its own with its own copy of the
//! walk's body, 256 in 20 programs, so one that was forgotten shows as solid trees at one setting only.
//! The four of the distant shadows have the same with FRUKI_MOTOR_FAR_LEAVES alone, and as they are in every pack without.
//! (What the test itself answers: `renewed/leaves.rs` in the native renderer, on the card.)
use std::fs;
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace")
}

#[test]
fn sun_shadow_record_branches_test_the_candidate_uv_before_commit() {
    let (mut regular, mut distant, mut sites, mut far_sites) = (0, 0, 0, 0);
    for entry in fs::read_dir(dir()).unwrap() {
        let name = entry.unwrap().path();
        if !name.to_string_lossy().ends_with(".compute.hlsl") {
            continue;
        }
        let source = fs::read_to_string(&name).unwrap();
        let header = source.lines().next().unwrap();
        if header.contains("compute: CS_RTDistantShadowTrace") {
            let mut lines = source.lines().map(str::trim);
            while let Some(line) = lines.next() {
                // (Another `3u ==` there reads a picture of the screen.)
                if line.contains("3u == (7u & asuint(asfloat(heap_srv_raw(") {
                    let decision = line.split_whitespace().next().unwrap();
                    assert_eq!(lines.next().unwrap(), "#ifdef FRUKI_MOTOR_FAR_LEAVES", "{header} {line}");
                    let guard = lines.next().unwrap();
                    assert!(guard.starts_with(&format!("if ({decision} != 0u && !sun_uv_alpha_passes(")) && guard.contains("sun_far_radius("), "{header} {line}");
                    assert_eq!([lines.next().unwrap(), lines.next().unwrap()], [&format!("{decision} = 0u;"), "#endif"], "{header}");
                    far_sites += 1;
                }
            }
            assert!(source.lines().collect::<Vec<_>>().windows(3).any(|l| l == ["#ifdef FRUKI_MOTOR_FAR_LEAVES", "#include \"sun_uv_alpha.hlsli\"", "#endif"]), "{header}");
            distant += 1;
        }
        if !header.contains("compute: RTShadowTrace32") {
            continue;
        }
        regular += 1;
        assert!(source.contains("#include \"sun_uv_alpha.hlsli\""), "{header}");
        let queries = source.matches(".CommitNonOpaqueTriangleHit();").count();
        let args = "rq.CandidatePrimitiveIndex(), rq.CandidateTriangleBarycentrics()";
        assert_eq!(source.matches(args).count(), queries, "{header}");
        let mut bodies = 0;
        let mut lines = source.lines().map(str::trim);
        while let Some(line) = lines.next() {
            if line.contains("3u == (7u & asuint(asfloat(heap_") {
                let decision = line.split_whitespace().next().unwrap();
                let guard = format!("if ({decision} != 0u && !sun_uv_alpha_passes(");
                assert!(lines.next().unwrap().starts_with(&guard), "{header} {line}");
                assert_eq!(lines.next().unwrap(), format!("{decision} = 0u;"), "{header}");
                bodies += 1;
            }
        }
        assert_eq!(bodies, queries, "{header}");
        assert_eq!(source.matches("sun_uv_alpha_passes(").count(), queries, "{header}");
        sites += bodies;
    }
    // (Two of the four have one body for all their rays.)
    assert_eq!((regular, sites, distant, far_sites), (20, 256, 4, 6));
}
