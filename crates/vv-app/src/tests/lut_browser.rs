use super::*;
use vv_core::lut::Cube;
use vv_core::{Clip, ClipId, ClipSource, KeyframeValue, Rational, Track, TrackKind};
use vv_media::test_support::TempDir;

#[test]
fn lut_folder_scans_nested_files_and_rejects_bad_cubes() {
    let dir = TempDir::new("lut-folder");
    let child = dir.join("Looks");
    std::fs::create_dir(&child).unwrap();
    let a = child.join("warm.CUBE");
    let b = child.join("broken.cube");
    std::fs::write(&a, "LUT_1D_SIZE 2\n0 0 0\n1 1 1").unwrap();
    std::fs::write(&b, "LUT_1D_SIZE 2\n0 0 0").unwrap();
    std::fs::write(child.join("readme.txt"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&child, child.join("loop")).unwrap();
    assert_eq!(list(&dir).unwrap(), [b.clone(), a.clone()]);
    assert_eq!(LutFile::link(&dir, &a).unwrap().name, "warm.CUBE");
    assert!(LutFile::link(&dir, &b).is_err());
}

fn sample(name: &str) -> LutFile {
    LutFile {
        name: name.into(),
        cube: Cube::parse("LUT_1D_SIZE 2\n0 1 0\n0 1 0").unwrap().into(),
    }
}

#[test]
fn lut_preview_does_not_change_the_project_and_replacing_preserves_keys() {
    let mut app = VenturiApp::default();
    let timeline = app.ensure_timeline();
    let tl = &mut app.session.project.timelines[timeline];
    let clip_id = ClipId(901);
    let mut track = Track::new(TrackKind::Video);
    let mut clip =
        Clip::from_source_range(clip_id, ClipSource::SolidColor, 0, 20, 0, Rational::one());
    append(&mut clip.effects.filters, sample("One.cube"));
    append(&mut clip.effects.filters, sample("Two.cube"));
    track.clips.push(clip);
    tl.tracks = vec![track];
    app.timeline_state.selected.insert((0, clip_id));
    for (frame, strength) in [(0, 0.0), (10, 100.0)] {
        app.apply_effect_changes(
            vec![upsert_keyframe(
                (timeline, 0, clip_id),
                frame,
                KeyframeValue::FilterAmount(FilterKind::Lut(1), strength),
            )],
            false,
        );
    }
    let dir = TempDir::new("lut-panel");
    app.settings.lut_dir = Some(dir.to_path_buf());
    app.effects_panel.luts = Browser {
        root: app.settings.lut_dir.clone(),
        file: Some(sample("New.cube")),
        audition: true,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let draw = |app: &mut VenturiApp, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        app.effects_panel.luts.preview = None;
        let mut out = ctx.run_ui(input, |ui| app.show_luts(ui, ""));
        out.textures_delta.clear();
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::epaint::Shape::Text(text) if text.galley.text().contains("Two.cube") => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let pos = draw(&mut app, vec![]).unwrap();
    let original = &app.session.project.timelines[timeline].tracks[0].clips[0];
    assert_eq!(original.effects.filters.len(), 2);
    let preview = app.effects_panel.luts.preview_clip(0, original).unwrap();
    assert_eq!(preview.effects.filters.len(), 3);
    assert!(app.effects_panel.luts.preview_clip(1, original).is_none());
    for pressed in [true, false] {
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.effects_panel.luts.preview.is_none());
    let check = |project: &vv_core::Project, name: &str| {
        let filters = &project.timelines[timeline].tracks[0].clips[0]
            .effects
            .filters;
        assert_eq!(filters.len(), 2);
        assert!(filters[0].amount.is_constant());
        assert_eq!(filters[1].amount.value_at(5), 50.);
        assert_eq!(filters[1].lut.as_ref().unwrap().name, name);
    };
    check(&app.session.project, "New.cube");
    app.session.history.undo(&mut app.session.project);
    check(&app.session.project, "Two.cube");
    app.session.history.redo(&mut app.session.project);
    let path = dir.join("project.ron");
    vv_core::save_project(&app.session.project, &path).unwrap();
    check(&vv_core::load_project(&path).unwrap(), "New.cube");
}

fn project_with_luts(files: &[LutFile]) -> VenturiApp {
    let mut app = VenturiApp::default();
    let timeline = app.ensure_timeline();
    let mut track = Track::new(TrackKind::Video);
    let mut clip = Clip::from_source_range(
        ClipId(901),
        ClipSource::SolidColor,
        0,
        20,
        0,
        Rational::one(),
    );
    for file in files {
        append(&mut clip.effects.filters, file.clone());
    }
    track.clips.push(clip);
    app.session.project.timelines[timeline].tracks = vec![track];
    app
}

fn table(project: &vv_core::Project, index: usize) -> Option<&std::sync::Arc<Cube>> {
    project.timelines.values().next().unwrap().tracks[0].clips[0]
        .effects
        .filters[index]
        .lut
        .as_ref()
        .unwrap()
        .cube
        .data()
}

#[test]
fn lut_links_follow_the_folder_but_never_silently_change_content() {
    let dir = TempDir::new("lut-link");
    let base = dir.join("Looks");
    let folder = base.join("nested");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Log.cube");
    let text = "LUT_1D_SIZE 2\n0 0 0\n1 1 1";
    std::fs::write(&path, text).unwrap();
    let linked = LutFile::link(&base, &path).unwrap();
    let app = project_with_luts(&[linked.clone(), linked]);
    let project = dir.join("test.vvproj");
    vv_core::save_project(&app.session.project, &project).unwrap();
    let ron = std::fs::read_to_string(&project).unwrap();
    assert!(ron.contains("nested/Log.cube"));
    assert!(!ron.contains("LUT_1D_SIZE") && !ron.contains("Looks"));
    let moved = dir.join("Moved");
    std::fs::rename(base, &moved).unwrap();
    let mut loaded = vv_core::load_project(&project).unwrap();
    assert!(loaded.resolve_luts(Some(&moved)).is_empty());
    assert!(std::sync::Arc::ptr_eq(
        table(&loaded, 0).unwrap(),
        table(&loaded, 1).unwrap()
    ));
    let file = moved.join("nested/Log.cube");
    std::fs::write(&file, "LUT_1D_SIZE 2\n0 1 0\n1 1 1").unwrap();
    let errors = loaded.resolve_luts(Some(&moved));
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("changed"));
    assert!(table(&loaded, 0).is_none());
    std::fs::remove_file(&file).unwrap();
    assert_eq!(loaded.resolve_luts(Some(&moved)).len(), 1);
    vv_core::save_project(&loaded, &project).unwrap();
    std::fs::write(file, text).unwrap();
    let mut app = VenturiApp::default();
    app.settings.lut_dir = Some(moved);
    app.load_project_from(project);
    assert!(table(&app.session.project, 1).is_some());
}

#[test]
fn lut_copies_reopen_without_a_folder_and_share_one_table() {
    let dir = TempDir::new("lut-embed");
    let file = dir.join("A.cube");
    std::fs::write(&file, "LUT_1D_SIZE 2\n0 1 0\n1 1 1").unwrap();
    let linked = LutFile::link(&dir, &file).unwrap();
    let app = project_with_luts(&[
        linked.embedded().unwrap(),
        sample_with_same_cube(&linked),
        linked,
    ]);
    let path = dir.join("project.vvproj");
    vv_core::save_project(&app.session.project, &path).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path)
            .unwrap()
            .matches("LUT_1D_SIZE")
            .count(),
        1
    );
    std::fs::remove_file(file).unwrap();
    let mut loaded = vv_core::load_project(&path).unwrap();
    assert_eq!(loaded.resolve_luts(None).len(), 1);
    assert!(std::sync::Arc::ptr_eq(
        table(&loaded, 0).unwrap(),
        table(&loaded, 1).unwrap()
    ));
    assert!(table(&loaded, 2).is_none());
    vv_core::save_project(&loaded, &path).unwrap();
    assert!(table(&vv_core::load_project(&path).unwrap(), 1).is_some());
}

fn sample_with_same_cube(linked: &LutFile) -> LutFile {
    let mut result = linked.embedded().unwrap();
    result.name = "alias.cube".into();
    result
}

#[test]
fn lut_links_reject_traversal_and_external_symlinks() {
    let dir = TempDir::new("lut-escape");
    let base = dir.join("Looks");
    std::fs::create_dir(&base).unwrap();
    let file = dir.join("external.cube");
    std::fs::write(&file, "LUT_1D_SIZE 2\n0 0 0\n1 1 1").unwrap();
    assert!(LutFile::link(&base, &file).is_err());
    assert!(LutFile::link(&base, &base.join("../external.cube")).is_err());
    #[cfg(unix)]
    {
        let link = base.join("escape.cube");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(LutFile::link(&base, &link).is_err());
    }
}
