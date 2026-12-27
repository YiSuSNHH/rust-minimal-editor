//! Luật cơ bản của registry: cài extension, quan hệ, lọc, giá trị.

mod fixture;
use fixture::*;
use yisus_core_entity::*;

#[test]
fn moving_sidebar_keeps_its_views_in_the_new_area() {
    let mut registry = editor();
    let sidebar = EntityId::main("sidebar");
    let left = relations_of(&registry, "window", "left");
    assert_eq!(left, ["sidebar"]);
    registry.relate(Relation::new(sidebar.clone(), EntityId::main("window"), "right")).unwrap();
    assert!(relations_of(&registry, "window", "left").is_empty());
    assert_eq!(relations_of(&registry, "window", "right"), ["sidebar"]);
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["explorer", "folder_search"]);
}

#[test]
fn dimension_hides_a_relation_outside_its_context() {
    let mut registry = editor();
    registry.install(module("code_action", "Code action", &["view"], vec![], vec![])).unwrap();
    registry.relate(Relation::new(EntityId::main("code_action"), EntityId::main("sidebar"), "body").with("language", "rust")).unwrap();
    let context = |name: &str| Values::from([("language".to_string(), name.into())]);
    let sidebar = EntityId::main("sidebar");
    assert!(registry.related(&sidebar, "body", &context("rust")).unwrap().iter().any(|r| r.entity.extended_type == "code_action"));
    assert!(!registry.related(&sidebar, "body", &context("php")).unwrap().iter().any(|r| r.entity.extended_type == "code_action"));
}

#[test]
fn metric_orders_relations_and_ties_keep_placement_order() {
    let mut registry = editor();
    let body = EntityId::main("sidebar");
    // explorer có order 1, folder_search có order 2 trong bộ mặc định.
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["explorer", "folder_search"]);
    registry.relate(Relation::new(EntityId::main("explorer"), body.clone(), "body").with("order", 3)).unwrap();
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["folder_search", "explorer"]);
}

#[test]
fn theme_reads_its_colour_and_falls_back_to_the_default() {
    let mut registry = editor();
    let github = EntityId::new("color-theme", "github-light");
    assert_eq!(registry.value(&github, "keyword"), Ok(&"#cf222e".into()));
    assert_eq!(registry.value(&github, "background"), Ok(&"#ffffff".into()));
    let all = registry.resolved(&github).unwrap();
    assert_eq!(all.get("background"), Some(&"#ffffff".into()));
    assert_eq!(all.get("keyword"), Some(&"#cf222e".into()));

    registry.set(&github, "background", "#fafafa".into()).unwrap();
    assert_eq!(registry.value(&github, "background"), Ok(&"#fafafa".into()));
    registry.reset(&github, "background").unwrap();
    assert_eq!(registry.value(&github, "background"), Ok(&"#ffffff".into()));
    assert_eq!(registry.set(&github, "keyword", "red".into()), Err(EntityError::BadValue { key: "keyword".into() }));
    assert_eq!(registry.value(&github, "keyword"), Ok(&"#cf222e".into()), "giá trị sai không ghi đè");
}

#[test]
fn extension_adds_an_attribute_and_old_entities_get_its_default() {
    let mut registry = editor();
    let mut extension = Extension::new("code-action");
    extension.added_attributes = vec![(
        "color-theme".into(),
        AttributeSet::new("code-action", "Code action", vec![Attribute::new("code-action.hint", "Gợi ý", ValueType::Color, "#9a6700")]),
    )];
    registry.install(extension).unwrap();
    let github = EntityId::new("color-theme", "github-light");
    assert_eq!(registry.value(&github, "code-action.hint"), Ok(&"#9a6700".into()));

    let mut clash = Extension::new("clash");
    clash.added_attributes = vec![(
        "color-theme".into(),
        AttributeSet::new("clash", "Trùng", vec![Attribute::new("keyword", "Trùng", ValueType::Color, "#000000")]),
    )];
    assert_eq!(registry.install(clash), Err(EntityError::Duplicate { key: "keyword".into() }));
}

#[test]
fn a_failed_install_leaves_nothing_behind() {
    let mut registry = editor();
    let mut broken = module("outline", "Outline", &["view"], vec![], vec![]);
    broken.relations.push(Relation::new(EntityId::main("outline"), EntityId::main("nowhere"), "body"));
    assert_eq!(registry.install(broken), Err(EntityError::UnknownEntity { id: EntityId::main("nowhere") }));
    assert!(registry.entity(&EntityId::main("outline")).is_none());
    registry.install(module("outline", "Outline", &["view"], vec![], vec![])).expect("cài lại được");
}

#[test]
fn wrong_standard_unknown_slot_and_cycles_are_refused() {
    let mut registry = editor();
    let explorer = EntityId::main("explorer");
    let wrong = registry.relate(Relation::new(explorer.clone(), EntityId::main("sidebar"), "top"));
    assert!(matches!(wrong, Err(EntityError::NotFit { .. })), "{wrong:?}");
    let missing = registry.relate(Relation::new(explorer.clone(), EntityId::main("sidebar"), "footer"));
    assert!(matches!(missing, Err(EntityError::UnknownSlot { .. })), "{missing:?}");
    let itself = registry.relate(Relation::new(EntityId::main("sidebar"), EntityId::main("sidebar"), "body"));
    assert_eq!(itself, Err(EntityError::Cycle { id: EntityId::main("sidebar") }));
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["explorer", "folder_search"]);
}
