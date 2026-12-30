use stonenote_core::{
    Canvas, Element, ElementEdit as Edit, PageSize, StrokeStyle, Tool, Transform,
    media::{Kind, Placement, Resource},
};
use stonenote_ink::Brush;

fn line(c: &mut Canvas, y: f64) -> Element {
    c.set_tool(Tool::Pen);
    c.set_pen_style(StrokeStyle {
        brush: Brush::PressurePen { min: 1., max: 3. },
        ..Default::default()
    });
    let id = c.contact(1, 5, [10., y], Some(0.25), false).unwrap();
    c.contact(1, 6, [110., y], Some(1.1), false);
    c.end(1);
    Element::Ink(id)
}
fn image(c: &mut Canvas) -> Element {
    let r = Resource::new(Kind::Image, vec![73; 37]).unwrap();
    Element::Object(
        c.insert_object(
            0,
            r.source(0).unwrap(),
            Placement {
                origin: [20., 20.],
                crop: Some([[1., 1.], [8., 8.]]),
                ..Default::default()
            },
        )
        .unwrap(),
    )
}
fn bytes(c: &mut Canvas) -> Vec<u8> {
    c.snapshot().unwrap().encode().unwrap()
}

#[test]
fn mixed_transform_uses_one_pivot_and_survives_reopen() {
    let mut c = Canvas::default();
    let a = line(&mut c, 20.);
    let b = image(&mut c);
    let raw = c.strokes()[0].samples().to_vec();
    let original = c.media(0).unwrap().objects()[0].placement();
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    let grouped = bytes(&mut c);
    let delta = Transform::around([21., 39.], 2., 0.71, [8., -12.]).unwrap();
    assert!(c.edit_elements(
        0,
        &[b],
        Edit::Transform {
            delta,
            scale_width: true
        }
    ));
    assert_eq!(raw, c.strokes()[0].samples());
    assert_eq!(c.strokes()[0].origin(), delta.map(raw[0].pos));
    assert_eq!(
        c.strokes()[0].style().brush,
        Brush::PressurePen { min: 2., max: 6. }
    );
    let obj = c.media(0).unwrap().objects()[0].placement();
    assert_eq!(obj.crop, original.crop);
    assert_eq!(obj.origin, delta.map(original.origin));
    assert!((c.groups(0).unwrap()[0].angle() - 0.71).abs() < 1e-12);
    let changed = bytes(&mut c);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), grouped);
    assert!(c.redo());
    assert_eq!(bytes(&mut c), changed);
    let mut opened = Canvas::decode(&changed).unwrap();
    assert_eq!(bytes(&mut opened), changed);
    let o = opened.media(0).unwrap().objects()[0].id();
    let s = Element::Ink(opened.strokes()[0].id());
    assert!(
        opened
            .group_of(0, s)
            .unwrap()
            .members()
            .contains(&Element::Object(o))
    );
    assert!(!opened.place_object(0, o, Placement::default()));
    assert!(opened.remove_object(0, o));
    assert_eq!(opened.stroke_count(), 0);
    assert!(opened.groups(0).unwrap().is_empty());
    assert!(opened.undo());
    assert_eq!(bytes(&mut opened), changed);
}

#[test]
fn flatten_ungroup_and_batch_delete_preserve_order_and_undo() {
    let mut c = Canvas::default();
    let a = line(&mut c, 20.);
    let b = image(&mut c);
    line(&mut c, 40.);
    image(&mut c);
    let d = line(&mut c, 60.);
    let e = image(&mut c);
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    assert!(c.edit_elements(0, &[d, e], Edit::Group));
    let old = c.groups(0).unwrap().to_vec();
    let before = bytes(&mut c);
    assert!(c.edit_elements(0, &[b, d], Edit::Group));
    assert_eq!(c.groups(0).unwrap().len(), 1);
    assert_eq!(c.group_of(0, e).unwrap().members().len(), 4);
    assert!(c.edit_elements(0, &[e], Edit::Ungroup));
    assert!(c.groups(0).unwrap().is_empty());
    assert!(c.undo() && c.undo());
    assert_eq!(c.groups(0).unwrap(), old);
    assert!(!c.edit_elements(0, &[a], Edit::Group));
    assert!(c.can_redo());
    assert!(c.edit_elements(0, &[a, e], Edit::Delete));
    assert_eq!(c.stroke_count(), 1);
    assert_eq!(c.media(0).unwrap().objects().len(), 1);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), before);
    assert!(c.redo() && c.undo() && c.clear() && c.undo());
    assert_eq!(bytes(&mut c), before);
}

#[test]
fn eraser_follows_placed_geometry_and_dissolves_singletons() {
    let mut c = Canvas::default();
    let a = line(&mut c, 20.);
    let b = image(&mut c);
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    let delta = Transform::new([0., 2.], [140., 0.]).unwrap();
    assert!(c.edit_elements(
        0,
        &[a],
        Edit::Transform {
            delta,
            scale_width: false
        }
    ));
    let before = bytes(&mut c);
    c.set_tool(Tool::AreaEraser { diameter_dip: 10 });
    for p in [[30., 20.], [100., 120.]] {
        c.contact(2, 9, p, None, false);
        c.end(2);
    }
    assert_eq!(c.stroke_count(), 2);
    let group = c.group_of(0, b).unwrap();
    assert_eq!(group.members().len(), 3);
    for s in c.strokes() {
        assert!(group.members().contains(&Element::Ink(s.id())));
        assert_eq!(s.transform(), delta);
        assert_eq!(s.style().brush, Brush::PressurePen { min: 1., max: 3. });
        assert_eq!(s.origin()[0], 100.);
    }
    let cut = bytes(&mut c);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), before);
    assert!(c.redo());
    assert_eq!(bytes(&mut c), cut);
    let mut c = Canvas::decode(&cut).unwrap();
    c.set_tool(Tool::StrokeEraser { diameter_dip: 4 });
    c.contact(2, 10, [100., 40.], None, false);
    assert_eq!(c.groups(0).unwrap()[0].members().len(), 2);
    c.contact(2, 11, [100., 210.], None, false);
    c.end(2);
    assert!(c.groups(0).unwrap().is_empty());
    assert_eq!(c.media(0).unwrap().objects().len(), 1);
    assert!(c.undo());
    assert_eq!(bytes(&mut c), cut);
    assert!(c.redo());
    assert_eq!(c.stroke_count(), 0);
}

#[test]
fn invalid_commands_never_partially_apply_or_discard_redo() {
    let mut c = Canvas::paged(&[PageSize::A4, PageSize::A4]).unwrap();
    let a = line(&mut c, 20.);
    let b = image(&mut c);
    let y = c.layout().page(1).unwrap().origin[1] + 10.;
    let off = line(&mut c, y);
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    assert!(c.edit_elements(0, &[b], Edit::ScaleWidth(1.5)));
    assert_eq!(
        c.strokes_on(0)[0].style().brush,
        Brush::PressurePen { min: 1.5, max: 4.5 }
    );
    assert!(c.undo());
    let before = bytes(&mut c);
    assert!(!c.edit_elements(0, &[a, off], Edit::Delete));
    assert!(!c.edit_elements(0, &[b], Edit::ScaleWidth(f64::NAN)));
    assert!(!c.edit_elements(
        0,
        &[b],
        Edit::Transform {
            delta: Transform::default(),
            scale_width: true
        }
    ));
    assert!(!c.edit_elements(
        0,
        &[a],
        Edit::Transform {
            delta: Transform::new([1e6, 0.], [0.; 2]).unwrap(),
            scale_width: true
        }
    ));
    assert_eq!(bytes(&mut c), before);
    assert!(c.can_redo());
    assert!(c.move_page(0, 1));
    assert!(c.group_of(1, a).is_some());
    assert!(c.undo());
    assert_eq!(bytes(&mut c), before);
}

#[test]
fn malformed_groups_are_rejected_even_with_valid_crc() {
    let mut c = Canvas::default();
    let a = line(&mut c, 20.);
    let b = line(&mut c, 30.);
    assert!(c.edit_elements(0, &[a, b], Edit::Group));
    let data = bytes(&mut c);
    let end = 24 + u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    for (offset, patch) in [
        (22, f64::NAN.to_le_bytes().to_vec()),
        (14, 1u32.to_le_bytes().to_vec()),
        (4, 0u32.to_le_bytes().to_vec()),
        (4, 9u32.to_le_bytes().to_vec()),
        (5, vec![1]),
    ] {
        let mut bad = data.clone();
        bad[end - offset..end - offset + patch.len()].copy_from_slice(&patch);
        let crc = crc32fast::hash(&bad[24..end]);
        bad[20..24].copy_from_slice(&crc.to_le_bytes());
        assert!(Canvas::decode(&bad).is_err());
    }
}
