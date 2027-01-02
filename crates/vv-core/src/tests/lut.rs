use super::*;

const SWAP: &str = "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";

#[test]
fn shaper_uses_each_domain_and_preserves_out_of_range_output() {
    let source = "\u{feff}TITLE \"Camera #1\" # notes\r\nDOMAIN_MIN -1 0 1\nDOMAIN_MAX 1 4 2\nLUT_1D_SIZE 3\n-1 0 0\n0 0.25 1\n1 1 2e0";
    let lut = Cube::parse(source).unwrap();
    assert_eq!(lut.sample([-4.0, 3.0, 5.0]), [-1.0, 0.625, 2.0]);
    assert_eq!(lut.sample([0.0, 2.0, 1.5]), [0.0, 0.25, 1.0]);
}

#[test]
fn lattice_uses_red_fastest_and_clamps_coordinates() {
    let lut = Cube::parse(SWAP).unwrap();
    assert_eq!(lut.sample([-2.0, 0.5, 3.0]), [1.0, 0.5, 0.0]);
    assert_eq!(lut.sample([0.25, 0.5, 0.75]), [0.75, 0.5, 0.25]);
}

#[test]
fn shaper_runs_before_the_lattice_with_two_independent_ranges() {
    let lut = Cube::parse(&format!(
        "LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE -2 2\nLUT_3D_INPUT_RANGE 1 3\n{}",
        SWAP.replace("SIZE 2\n", "SIZE 2\n1 3 2\n3 1 2\n")
    ))
    .unwrap();
    assert_eq!(lut.sample([1.0, -2.0, 0.0]), [0.5, 1.0, 0.75]);
}

#[test]
fn tetrahedra_match_all_six_fraction_orders_including_ties() {
    // At binary corners, products of two coordinates interpolate to their minimum.
    let lut = Cube::parse("LUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n1 0 0\n0 0 0\n0 0 1\n0 1 0\n1 1 1")
        .unwrap();
    for r in [0.25_f32, 0.5, 0.75] {
        for g in [0.25_f32, 0.5, 0.75] {
            for b in [0.25_f32, 0.5, 0.75] {
                assert_eq!(lut.sample([r, g, b]), [r.min(g), g.min(b), b.min(r)]);
            }
        }
    }
}

#[test]
fn higher_cells_use_their_own_offsets_and_the_last_corner() {
    let mut s = "LUT_3D_SIZE 3\n".to_owned();
    for b in 0..3 {
        for g in 0..3 {
            for r in 0..3 {
                s += &format!("{r} {g} {b}\n");
            }
        }
    }
    let lut = Cube::parse(&s).unwrap();
    assert_eq!(lut.sample([0.75, 0.875, 1.0]), [1.5, 1.75, 2.0]);
}

#[test]
fn rejects_broken_headers_and_payloads() {
    for s in [
        "",
        "0 0 0",
        "LUT_3D_SIZE 99999999999",
        "LUT_1D_SIZE 1\n0 0 0",
        "LUT_1D_SIZE 2\n0 0 0",
        "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n2 2 2",
        "LUT_1D_SIZE 2\n0 0 0\n1 1 inf",
        "LUT_1D_SIZE 2\n0 0 0\nNaN 1 1",
        "LUT_1D_SIZE 2\n0 0 0 0\n1 1 1",
        "LUT_1D_SIZE 2\n0 0 0\nTITLE \"late\"\n1 1 1",
        "LUT_1D_SIZE 2\nLUT_1D_SIZE 2\n0 0 0\n1 1 1",
        "DOMAIN_MAX 1 0 1\nLUT_1D_SIZE 2\n0 0 0\n1 1 1",
        "LUT_1D_INPUT_RANGE 1 0\nLUT_1D_SIZE 2\n0 0 0\n1 1 1",
        "LUT_3D_INPUT_RANGE 0 1\nLUT_1D_SIZE 2\n0 0 0\n1 1 1",
        "DOMAIN_MIN 0 0 0\nLUT_1D_INPUT_RANGE 0 1\nLUT_1D_SIZE 2\n0 0 0\n1 1 1",
    ] {
        assert!(Cube::parse(s).is_err(), "{s}");
    }
    assert_eq!(Cube::parse("# note\nLUT_3D_SIZE 500").unwrap_err().line, 2);
}

#[test]
fn hdr_shaper_preserves_negative_and_superwhite_values() {
    let cube = Cube::parse("LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE -2 6\n-2 -2 -2\n6 6 6").unwrap();
    assert_eq!(cube.sample([-0.5, 1.25, 4.0]), [-0.5, 1.25, 4.0]);
    assert_eq!(cube.sample([-4.0, 9.0, 0.0]), [-2.0, 6.0, 0.0]);
}

#[test]
fn shaper_and_lattice_use_separate_extended_domains() {
    let text = format!(
        "LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE -1 3\nLUT_3D_INPUT_RANGE -2 6\n{}-2 -2 -2\n6 6 6\n{}",
        "LUT_3D_SIZE 2\n",
        SWAP.lines().skip(1).collect::<Vec<_>>().join("\n")
    );
    let cube = Cube::parse(&text).unwrap();
    assert_eq!(cube.sample([-1.0, 1.0, 2.0]), [0.75, 0.5, 0.0]);
}
