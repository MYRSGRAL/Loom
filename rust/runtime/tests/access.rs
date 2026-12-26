#![forbid(unsafe_code)]
use loom_runtime::access::{AccessHost, Role, Unattended};
use loom_runtime::binary::DecodeProfile;
use loom_runtime::document::decode;
use loom_runtime::layout::box_model::Size;
use loom_runtime::layout::engine::TextAnswer;
use loom_runtime::layout::page::{PageLayout, TextHost, TextItem};
use loom_runtime::model::Trust;
use loom_runtime::session::Session;

const PAGE: &[u8] = include_bytes!("../../../Tests/Fixtures/format/format.v9.loomb");

struct Lines;

impl TextHost for Lines {
    fn text(&mut self, item: TextItem<'_>, _: f64) -> TextAnswer {
        TextAnswer {
            size: Size {
                width: item.text.len() as f64 * 8.0,
                height: 16.0,
            },
            reusable: true,
        }
    }

    fn image(&mut self, _: &str) -> Size {
        Size { width: 16.0, height: 16.0 }
    }
}

struct Menus;

impl AccessHost for Menus {
    fn offers_text_actions(&self, _: u32) -> bool {
        true
    }
}

#[test]
fn a_page_is_read_in_order_and_a_button_speaks_its_content() {
    let document = decode(PAGE, DecodeProfile::Bundled).unwrap();
    let mut session = Session::open(document, Trust::App).unwrap();
    let mut page = PageLayout::default();
    let viewport = Size { width: 400.0, height: 700.0 };
    page.show(&mut session, &mut Lines, viewport).unwrap();
    let nodes = page.access(&session, &Unattended).unwrap();
    assert!(nodes.iter().any(|node| node.role == Role::StaticText));
    assert!(nodes.iter().any(|node| node.role == Role::Button && !node.label.is_empty()));
    for (at, node) in nodes.iter().enumerate() {
        assert!(node.parent.is_none_or(|parent| (parent as usize) < at));
        assert!(node.enabled);
    }
    let menus = page.access(&session, &Menus).unwrap();
    assert!(menus.iter().any(|node| node.role == Role::Group));
    assert_eq!(menus.len(), nodes.len());
}

#[test]
fn roles_have_the_names_that_documents_use() {
    assert_eq!(Role::named("switch"), Some(Role::Toggle));
    assert_eq!(Role::named("checkbox"), Role::named("checkBox"));
    assert_eq!(Role::named("sensitive"), Some(Role::StaticText));
    assert_eq!(Role::named("none"), None);
    assert!(Role::exposes_children("tabGroup"));
    assert!(!Role::exposes_children("group"));
    assert!(Role::RadioButton.holds_state() && !Role::Slider.holds_state());
}
