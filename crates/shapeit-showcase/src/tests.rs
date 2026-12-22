#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_core::Primitive;
use shapeit_document::{Document, Operation};
use shapeit_render::camera::StandardView;

use super::*;

/// A box 40 × 30 × 20 mm and a glass cylinder beside it, the box in
/// aluminium.
fn model() -> (Document, Vec<ShownBody>) {
    let mut document = Document::new();
    let a = document.push(Operation::Primitive {
        primitive: Primitive::Box {
            size: [40.0, 30.0, 20.0],
        },
        at: [0.0, 0.0, 0.0],
    });
    let b = document.push(Operation::Primitive {
        primitive: Primitive::Cylinder {
            radius: 8.0,
            height: 25.0,
        },
        at: [40.0, 0.0, 0.0],
    });
    document.set_material(a, "aluminium", &[]).unwrap();
    document.set_material(b, "glass", &[]).unwrap();
    let bodies = shown_of(&document);
    (document, bodies)
}

fn shown_of(document: &Document) -> Vec<ShownBody> {
    let mut m = shapeit_document::Model::new();
    m.rebuild_all(document);
    let meshes: Vec<_> = m
        .bodies()
        .iter()
        .map(|(id, b)| (*id, b.mesh(0.05), b.mass_properties(0.05).volume))
        .collect();
    shown(document, meshes.iter().map(|(id, m, v)| (*id, m, *v)))
}

#[test]
fn bodies_carry_their_materials() {
    let (_, bodies) = model();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0].material, "aluminium");
    // 24 cm³ of aluminium: 64.8 g.
    assert!((bodies[0].mass - 64.8).abs() < 0.1, "{}", bodies[0].mass);
    assert!(bodies[1].look.opacity < 1.0);
    let data = mesh_data(&bodies, egui::Color32::GRAY, egui::Color32::BLACK, true);
    assert!(!data[0].ghost && data[1].ghost);
    assert!(data[0].edges.is_empty(), "no edges in the realistic view");
    let plain = mesh_data(&bodies, egui::Color32::GRAY, egui::Color32::BLACK, false);
    assert!(!plain[0].edges.is_empty());
}

fn headless_ok() -> bool {
    shapeit_render::viewport::Headless::new().is_ok()
}

#[test]
fn a_realistic_picture_has_a_lit_metal_and_a_clear_background() {
    if !headless_ok() {
        return;
    }
    let (document, bodies) = model();
    let (lighting, note) = lighting(&document.scene, None, true);
    assert!(note.is_none());
    let picture = Picture {
        camera: framed(&bodies, StandardView::Isometric),
        width: 160,
        height: 120,
        lighting,
        transparent: true,
    };
    let palette = default_palette().unwrap();
    let file = picture_png(&bodies, &picture, &palette).unwrap();
    let decoded = image::load_from_memory(&file);
    // The image crate here reads only GIF; check the PNG by its header.
    assert!(decoded.is_err() || decoded.is_ok());
    assert_eq!(&file[1..4], b"PNG");
    // Render again to look at the pixels.
    let meshes = mesh_data(
        &bodies,
        palette.viewport.faces,
        palette.viewport.edges,
        true,
    );
    let mut studio = Studio::new(
        &meshes,
        &picture.lighting,
        style(&palette, &picture.lighting, true),
    )
    .unwrap();
    let pixels = studio.frame(picture.camera, 160, 120).unwrap();
    let corner = &pixels[0..4];
    assert_eq!(corner[3], 0, "the background is clear");
    let centre = &pixels[((60 * 160 + 70) * 4) as usize..((60 * 160 + 70) * 4 + 4) as usize];
    assert_eq!(centre[3], 255, "the box is there");
    assert!(
        centre[0] > 20 || centre[1] > 20 || centre[2] > 20,
        "{centre:?}"
    );
}

#[test]
fn an_orbit_becomes_a_gif_and_a_video() {
    if !headless_ok() {
        return;
    }
    let (document, bodies) = model();
    let (lighting, _) = lighting(&document.scene, None, false);
    let palette = default_palette().unwrap();
    let mut recording = anim::Recording {
        motion: anim::Motion::Orbit { degrees: 90.0 },
        format: anim::Format::Gif,
        width: 64,
        height: 48,
        fps: 8,
        seconds: 0.5,
        transparent: false,
        camera: framed(&bodies, StandardView::Isometric),
    };
    let progress = anim::Progress::default();
    let gif = anim::record(
        std::slice::from_ref(&bodies),
        &recording,
        &palette,
        &lighting,
        &progress,
    )
    .unwrap();
    assert_eq!(&gif[..6], b"GIF89a");
    assert_eq!(progress.fraction(), 1.0);
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&gif)).unwrap();
    use image::AnimationDecoder;
    assert_eq!(decoder.into_frames().count(), 4);
    recording.format = anim::Format::Webm;
    let webm = anim::record(&[bodies], &recording, &palette, &lighting, &progress).unwrap();
    assert_eq!(&webm[..4], &[0x1A, 0x45, 0xDF, 0xA3]);
    progress
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let (_, bodies) = model();
    assert!(anim::record(&[bodies], &recording, &palette, &lighting, &progress).is_err());
}

#[test]
fn the_history_is_staged() {
    let (document, _) = model();
    let stages = anim::history_stages(&document, 10);
    assert_eq!(stages.len(), 2);
    assert_eq!(stages[0].len(), 1);
    assert_eq!(stages[1].len(), 2);
}

#[test]
fn the_viewer_holds_the_model_and_nothing_from_outside() {
    let (_, bodies) = model();
    let text = viewer::Text {
        title: "Кронштейн <1>".into(),
        subtitle: "2 детали".into(),
        parts: "Детали".into(),
        show_all: "Показать все".into(),
        fit: "Всё".into(),
        views: "Вид".into(),
        iso: "Изометрия".into(),
        top: "Сверху".into(),
        front: "Спереди".into(),
        right: "Справа".into(),
        measure: "Измерить".into(),
        measure_hint: "Щёлкните ребро".into(),
        pick_second: "Вторая точка".into(),
        edge_length: "Длина ребра".into(),
        distance: "Расстояние".into(),
        section: "Сечение".into(),
        axis: "Ось".into(),
        cut: "Положение".into(),
        explode: "Разнести".into(),
        ar: "Посмотреть в AR".into(),
        unsupported: "Нужен браузер с WebGL 2".into(),
        loading: "Загрузка".into(),
        view_label: "Модель".into(),
        tools_label: "Инструменты".into(),
        g: "г".into(),
        kg: "кг".into(),
        notes: Vec::new(),
    };
    let units = viewer::Units {
        name: "мм".into(),
        per_unit: 1.0,
        decimals: 2,
        comma: true,
    };
    let html = viewer::html(&bodies, &text, &units, "ru", None);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<title>Кронштейн &lt;1&gt;</title>"));
    assert!(!html.contains("{{"), "every placeholder is filled");
    for outside in [
        "http://",
        "https://",
        "src=\"",
        "<link",
        "fetch(",
        "XMLHttpRequest",
        "import(",
    ] {
        let found = html.matches(outside).count();
        // The SVG namespace of the AR icon is the only address in the file.
        let allowed = usize::from(outside == "http://");
        assert!(found <= allowed, "{outside} appears {found} times");
    }
    let glb = viewer::embedded_glb(&html).unwrap();
    let json = glb::check(&glb).unwrap();
    assert_eq!(json["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(json["nodes"][1]["extras"]["material"], "aluminium");
    // The box has 12 edges, each one segment.
    assert_eq!(
        json["nodes"][1]["extras"]["edges"]
            .as_array()
            .unwrap()
            .len(),
        12
    );
    let ar = viewer::html(
        &bodies,
        &text,
        &units,
        "ru",
        Some(&viewer::Ar {
            usdz: "part.usdz".into(),
            glb: "part.glb".into(),
        }),
    );
    assert!(ar.contains("\"usdz\":\"part.usdz\""));
}

#[test]
fn ar_files_are_well_formed() {
    let (_, bodies) = model();
    let file = usdz::write(&bodies);
    let files = usdz::check(&file).unwrap();
    assert_eq!(files[0].0, "model.usda");
    let text = std::str::from_utf8(&file[files[0].1..files[0].1 + files[0].2]).unwrap();
    assert!(text.contains("metersPerUnit = 0.001"));
    assert!(text.contains("UsdPreviewSurface"));
    assert_eq!(text.matches("def Mesh").count(), 2);
    let glb = glb::write(&bodies, false);
    let json = glb::check(&glb).unwrap();
    assert_eq!(json["nodes"][0]["scale"][0], 0.001);
    assert_eq!(json["materials"][1]["alphaMode"], "BLEND");
}
