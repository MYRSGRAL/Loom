#![forbid(unsafe_code)]

use loom_compiler::{Options, Trust, compile, compile_with_performance_checks, libraries::Libraries};

#[test]
fn reports_host_pictures_only_when_the_layout_lacks_space_for_them() {
    let libraries = Libraries::standard();
    let options = Options {
        trust: Trust::App,
        prelude: None,
        libraries: &libraries,
        resolver: None,
        source_id: None,
        lints: true,
        pixels: false,
    };
    let declarations = r#"state photo = "photo:1"
state avatar = "avatar:1"
state rows = []
state loading = false
component PhotoCard(name) { VStack { Image(name).contentMode("fill") } }"#;
    for (view, prefix) in [
        (r#"Image("photo:42")"#, Some("a picture without a size or a placeholder")),
        (r#"Image("avatar:me")"#, Some("a picture without a size or a placeholder")),
        (r#"Image("https://example.com/a.jpg")"#, Some("a picture without a size or a placeholder")),
        (r#"Image("cover.webp")"#, Some("a picture without a size or a placeholder")),
        (r#"Image(photo)"#, Some("a picture without a size or a placeholder")),
        (r#"Image(avatar)"#, Some("a picture without a size or a placeholder")),
        (
            r#"ScrollView { List { for row in rows key row.id { Image("https://" + row.host) } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (
            r#"ScrollView { List { for row in rows key row.id { Image("photo:" + str(row.id)) } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (
            r#"ScrollView { List { for row in rows key row.id { Image(row.image).crossfade(0.2, hosted: true) } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (
            r#"ScrollView { List { for row in rows key row.id { Image(row.image).crossfade(loading ? 0.1 : 0.2, hosted: true) } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (
            r#"ScrollView { List { for row in rows key row.id { Image(row.image).crossfade(map(row.steps, s => s)[0], hosted: true) } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (r#"Image(loading ? "photo:1" : "photo:2")"#, Some("a picture without a size or a placeholder")),
        (
            r#"ScrollView { List { for row in rows key row.id { Image(row.image).contentMode("fill") } } }"#,
            Some("a picture without a size or a placeholder"),
        ),
        (r#"Image("photo:1").aspect(16 / 9)"#, Some("a picture without a size or a placeholder")),
        (r#"Image("photo:1").frame(width: 120)"#, Some("a picture without a height or a placeholder")),
        (r#"Image("photo:1").fillWidth()"#, Some("a picture without a height or a placeholder")),
        (r#"Image("photo:1").frame(height: 90)"#, Some("a picture without a width or a placeholder")),
        (r#"Image("photo:1").fillHeight()"#, Some("a picture without a width or a placeholder")),
        (r#"PhotoCard(name: photo)"#, Some("a picture without a size or a placeholder")),
        (r#"Image("photo").frame(width: 120, height: 90)"#, None),
        (r#"Image(photo).frame(width: 120, height: 90)"#, None),
        (r#"Image(photo).fillWidth().fillHeight()"#, None),
        (r#"Image(photo).fillWidth().aspect(16 / 9)"#, None),
        (r#"Image(photo).frame(width: 120).aspect(1.5)"#, None),
        (r#"Image(photo).frame(height: 90).aspect(1)"#, None),
        (r#"HStack { Image(photo).grow().frame(height: 90) }"#, None),
        (r#"VStack { Image(photo).grow().frame(width: 120) }"#, None),
        (r#"ZStack { Image("photo") }.frame(width: 120, height: 90)"#, None),
        (r#"ZStack { Rect().fill(.surface).frame(width: 120, height: 90); Image("photo") }"#, None),
        (r#"ZStack { Circle().fill(.surface).frame(width: 40, height: 40); Image(avatar) }"#, None),
        (r#"ZStack { if loading { Rect().fill(.surface).frame(width: 120, height: 90) }; Image(photo) }"#, None),
        (r#"VStack { Image("photo") }.frame(width: 120, height: 90)"#, None),
        (r#"Image(photo).holdsFirst()"#, None),
        (r#"Image(photo).hidden(true)"#, None),
        (r#"Image(photo).opacity(0)"#, None),
        (r#"Image("")"#, None),
        (r#"Image("xmark")"#, None),
        (r#"Image("chevron.right").color(.secondary)"#, None),
        (r#"Image("speaker.fill").symbol(size: 16, weight: .semibold)"#, None),
        (r#"Image("arrow.up").foreground(.accent)"#, None),
        (r#"Image("theme:Icon_Register_AddPhoto:accentText")"#, None),
        (r#"Image("icon.chatListMuted")"#, None),
        (r#"Image("next").flipsForRightToLeft()"#, None),
        (r#"Image("photo")"#, None),
        (r#"Image(photo).tint(.accent)"#, None),
        (r#"Image(photo).color(.secondary)"#, None),
        (r#"Image(photo).symbol(size: 18)"#, None),
        (r#"Image(photo).checkmark("selected")"#, None),
        (r#"Image("card").contentMode("slice 8 8 8 8")"#, None),
        (r#"ScrollView { List { for row in rows key row.id { Image(row.icon) } } }"#, None),
        (r#"ScrollView { List { for row in rows key row.id { Image(row.photo) } } }"#, None),
        (r#"ScrollView { List { for row in rows key row.id { Image("theme:" + row.name) } } }"#, None),
        (r#"ScrollView { List { for row in rows key row.id { Image("theme:" + row.name + "/dark") } } }"#, None),
    ] {
        let source = format!("{declarations}\nVStack {{\n{view}\n}}");
        let ordinary = compile(&source, &options).unwrap();
        let checked = compile_with_performance_checks(&source, &options).unwrap();
        assert_eq!(ordinary.document.encoded().unwrap(), checked.document.encoded().unwrap(), "{view}");
        assert!(!ordinary.warnings.iter().any(|w| w.message.contains("or a placeholder:")), "{view}");
        let found: Vec<_> = checked.warnings.iter().filter(|w| w.message.contains("or a placeholder:")).collect();
        if let Some(prefix) = prefix {
            assert_eq!(found.len(), 1, "{view}");
            assert!(found[0].message.starts_with(prefix), "{view}");
            assert!(!found[0].strict && found[0].file.is_none(), "{view}");
        } else {
            assert!(found.is_empty(), "{view}");
        }
    }
}
