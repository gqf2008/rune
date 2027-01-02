use super::*;
use crate::{
    Color, Cx, El, Env, Runtime, STATIC_INPUT_QUEUE_JS, TextEdit, TextStyle, Tx, col, el, text,
    text_input,
};
use rune_json::json;

struct Scene {
    search: TextEdit,
    name: TextEdit,
    bio: TextEdit,
    ro: TextEdit,
    dis_in: TextEdit,
    plain_in: TextEdit,
    sec_el: TextEdit,
    sec_model: TextEdit,
    in_sec: TextEdit,
    presses: Vec<(&'static str, bool)>,
    changes: Vec<(String, bool)>,
    submits: Vec<(String, bool)>,
}

impl Scene {
    fn new() -> Self {
        Self {
            search: TextEdit::new("init \"q\" & <x>"),
            name: TextEdit::new("Ada"),
            bio: TextEdit::new("line 1\n<line 2>"),
            ro: TextEdit::new("locked"),
            dis_in: TextEdit::new("off"),
            plain_in: TextEdit::new("must-not-export"),
            sec_el: TextEdit::new("secret-el-value"),
            sec_model: TextEdit::new("secret-model-value").secure(),
            in_sec: TextEdit::new("secret-box-value"),
            presses: Vec::new(),
            changes: Vec::new(),
            submits: Vec::new(),
        }
    }
}

fn view(s: &Scene, _: &mut Cx<Scene>) -> El {
    let style = TextStyle::new(14.0, 400.0);
    col()
        .key("root")
        .role("main")
        .size(400.0, 600.0)
        .child(
            text_input(&s.search, style)
                .key("search")
                .single_line()
                .role("searchbox")
                .label("Search docs")
                .placeholder("Find <anything>", Color::WHITE)
                .test_id("search-input")
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.search)
                .on_input_change(|s: &mut Scene, tx: &mut Tx| {
                    s.changes.push((s.search.text.clone(), tx.from_static_replay()));
                })
                .on_submit(|s: &mut Scene, tx: &mut Tx| {
                    s.submits.push((s.search.text.clone(), tx.from_static_replay()));
                })
                .size(240.0, 32.0),
        )
        .child(
            text_input(&s.name, style)
                .key("name")
                .single_line()
                .label("Name")
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.name)
                .size(240.0, 32.0),
        )
        .child(
            text_input(&s.bio, style)
                .key("bio")
                .label("Bio")
                .placeholder("Tell us more", Color::WHITE)
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.bio)
                .size(240.0, 64.0),
        )
        .child(
            text_input(&s.ro, style)
                .key("ro")
                .single_line()
                .read_only(true)
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.ro)
                .size(200.0, 32.0),
        )
        .child(
            text_input(&s.dis_in, style)
                .key("dis-in")
                .single_line()
                .disabled(true)
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.dis_in)
                .size(200.0, 32.0),
        )
        .child(
            text_input(&s.plain_in, style)
                .key("plain-in")
                .single_line()
                .placeholder("hidden-placeholder", Color::WHITE)
                .on_edit(|s: &mut Scene| &mut s.plain_in)
                .size(200.0, 32.0),
        )
        .child(
            text_input(&s.sec_el, style)
                .key("sec-el")
                .single_line()
                .secure()
                .placeholder("secret-ph", Color::WHITE)
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.sec_el)
                .size(200.0, 32.0),
        )
        .child(
            text_input(&s.sec_model, style)
                .key("sec-model")
                .single_line()
                .static_interactive()
                .on_edit(|s: &mut Scene| &mut s.sec_model)
                .size(200.0, 32.0),
        )
        .child(
            col().key("sec-box").secure().child(
                text_input(&s.in_sec, style)
                    .key("in-sec")
                    .single_line()
                    .static_interactive()
                    .on_edit(|s: &mut Scene| &mut s.in_sec)
                    .size(200.0, 32.0),
            ),
        )
        .child(
            el().key("submit")
                .role("button")
                .focusable(true)
                .static_interactive()
                .on_press(|s: &mut Scene, tx: &mut Tx| {
                    s.presses.push(("submit", tx.from_static_replay()));
                })
                .size(120.0, 36.0)
                .child(text("Go").key("submit-label")),
        )
        .child(
            el().key("dis-btn")
                .role("button")
                .disabled(true)
                .static_interactive()
                .on_press(|s: &mut Scene, tx: &mut Tx| {
                    s.presses.push(("dis-btn", tx.from_static_replay()));
                })
                .size(120.0, 36.0),
        )
        .child(
            el().key("aria-dis-btn")
                .role("button")
                .aria_disabled(true)
                .aria_disabled_pressable(true)
                .static_interactive()
                .on_press(|s: &mut Scene, tx: &mut Tx| {
                    s.presses.push(("aria-dis-btn", tx.from_static_replay()));
                })
                .size(120.0, 36.0),
        )
        .child(
            el().key("plain-btn")
                .role("button")
                .focusable(true)
                .on_press(|s: &mut Scene, tx: &mut Tx| {
                    s.presses.push(("plain-btn", tx.from_static_replay()));
                })
                .size(120.0, 36.0),
        )
}

fn boot() -> Runtime<Scene> {
    let mut rt = Runtime::new(Scene::new(), view, (400.0, 600.0), Env::default());
    rt.page_mode();
    rt.set_viewport((400.0, 600.0), 2.0);
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

#[test]
fn static_interactive_exports_native_controls_and_excludes_secure() {
    assert!(std::mem::size_of::<Tx>() <= 400);
    assert!(
        !STATIC_INPUT_QUEUE_JS.to_ascii_lowercase().contains("</script"),
        "queue script must be safe for inline <script> embedding"
    );

    let rt = boot();
    // Only `plain-in` is omitted among non-secure inputs; `sec-el`, `sec-model`, `sec-box` are secure.
    assert_eq!(rt.core().export_omitted_counts(), (1, 3));

    let nodes = rt.export_nodes();
    let find = |suffix: &str| {
        nodes
            .iter()
            .find(|n| n.path.ends_with(suffix))
            .unwrap_or_else(|| panic!("missing exported node {suffix}"))
    };

    let search = find("search");
    assert_eq!(search.tag, "input");
    assert!(search.attrs.contains("type=\"search\""), "{}", search.attrs);
    assert!(search.attrs.contains(&format!("data-rune-key=\"{}\"", search.path)), "{}", search.attrs);
    assert!(search.attrs.contains("placeholder=\"Find &lt;anything&gt;\""), "{}", search.attrs);
    assert!(search.attrs.contains("aria-label=\"Search docs\""), "{}", search.attrs);
    assert!(search.attrs.contains("data-testid=\"search-input\""), "{}", search.attrs);
    assert!(search.attrs.contains("value=\"init &quot;q&quot; &amp; &lt;x&gt;\""), "{}", search.attrs);

    let name = find("name");
    assert_eq!(name.tag, "input");
    assert!(name.attrs.contains("type=\"text\""), "{}", name.attrs);
    assert!(name.attrs.contains("value=\"Ada\""), "{}", name.attrs);

    let bio = find("bio");
    assert_eq!(bio.tag, "textarea");
    assert_eq!(bio.inner, "line 1\n&lt;line 2&gt;");
    assert!(bio.attrs.contains("placeholder=\"Tell us more\""), "{}", bio.attrs);
    assert!(bio.attrs.contains("aria-label=\"Bio\""), "{}", bio.attrs);

    assert!(find("ro").attrs.contains("readonly=\"\""));
    assert!(find("dis-in").attrs.contains("disabled=\"\""));

    let plain_in = find("plain-in");
    assert_eq!(plain_in.tag, "div");
    assert!(!plain_in.attrs.contains("data-rune-key"));

    let submit = find("submit");
    assert_eq!(submit.tag, "button");
    assert!(submit.attrs.contains("type=\"button\""), "{}", submit.attrs);
    assert!(submit.attrs.contains(&format!("data-rune-key=\"{}\"", submit.path)), "{}", submit.attrs);
    assert_eq!(find("submit-label").tag, "span", "children inside <button> must be phrasing elements");

    assert!(find("dis-btn").attrs.contains("disabled=\"\""));
    assert!(find("aria-dis-btn").attrs.contains("aria-disabled=\"true\""));
    assert!(!find("aria-dis-btn").attrs.contains(" disabled="));

    let plain_btn = find("plain-btn");
    assert_eq!(plain_btn.tag, "div");
    assert!(!plain_btn.attrs.contains("data-rune-key"));

    let (body, css) = page(&[(400.0, nodes)]);
    assert!(!body.contains("</input>"), "void <input> must not emit a closing tag: {body}");
    assert!(body.contains("</textarea>"), "{body}");
    assert!(css.starts_with(page::BASE_CSS));
    assert!(css.contains(page::CONTROL_CSS), "interactive page must include CONTROL_CSS");
    assert!(!body.contains("must-not-export"));
    assert!(!body.contains("hidden-placeholder"));

    for exclude_secure in [true, false] {
        let snap = rt
            .snapshot_static_html(StaticHtmlOptions::new().exclude_secure(exclude_secure))
            .expect("snapshot succeeds");
        for secret in ["secret-el-value", "secret-model-value", "secret-box-value", "secret-ph", "sec-el", "sec-model", "in-sec"] {
            assert!(!snap.body.contains(secret), "exclude_secure={exclude_secure} leaked {secret}: {}", snap.body);
        }
        assert!(!snap.to_fragment().contains("<script"), "to_fragment must remain script-free for innerHTML/CSP");
    }

    // Exact max_bytes cap accounts for CONTROL_CSS and interactive input values.
    let snap = rt.snapshot_static_html(StaticHtmlOptions::default()).unwrap();
    let exact = snap.byte_len();
    assert!(rt.snapshot_static_html(StaticHtmlOptions::new().max_bytes(exact)).is_ok());
    assert!(matches!(
        rt.snapshot_static_html(StaticHtmlOptions::new().max_bytes(exact - 1)),
        Err(StaticHtmlError::ExceedsMaxBytes { .. })
    ));

    // Template injection: automatic, explicit marker, and suppressed when external script is declared.
    let tpl = "<html><head><!-- rune:css --></head><body><!-- rune:body --></body></html>";
    let filled = snap.into_template(tpl);
    assert!(filled.contains("<script data-rune-static data-rune-static-queue>"));
    assert!(filled.contains(STATIC_INPUT_QUEUE_JS));

    let marked = "<html><head><!-- rune:css --><meta name=\"x\"><!-- rune:static-queue --></head><body><!-- rune:body --></body></html>";
    let filled_marked = snap.into_template(marked);
    assert!(filled_marked.contains("<meta name=\"x\"><script data-rune-static data-rune-static-queue>"));

    let csp_tpl = "<html><head><!-- rune:css --><script src=\"/q.js\" data-rune-static-queue></script></head><body><!-- rune:body --></body></html>";
    let filled_csp = snap.into_template(csp_tpl);
    assert!(!filled_csp.contains(STATIC_INPUT_QUEUE_JS), "external data-rune-static-queue suppresses inline script");

    // Non-interactive page omits CONTROL_CSS and queue script.
    let mut inert_rt = Runtime::new(
        (),
        |_, _| col().key("r").size(200.0, 100.0).child(text("Hello")),
        (200.0, 100.0),
        Env::default(),
    );
    inert_rt.frame(0.0);
    let inert_snap = inert_rt.snapshot_static_html(StaticHtmlOptions::default()).unwrap();
    assert!(!inert_snap.css.contains(page::CONTROL_CSS));
    assert!(!inert_snap.into_template(tpl).contains("<script"));
    assert!(!inert_snap.into_template(marked).contains("<!-- rune:static-queue -->"));
}

#[test]
fn static_replay_actions_deliver_value_selection_press_key_and_focus() {
    let mut rt = boot();
    let nodes = rt.export_nodes();
    let path_of = |suffix: &str| {
        nodes
            .iter()
            .find(|n| n.path.ends_with(suffix))
            .unwrap_or_else(|| panic!("missing {suffix}"))
            .path
            .clone()
    };
    let search_path = path_of("search");
    let name_path = path_of("name");
    let submit_path = path_of("submit");
    let plain_btn_path = path_of("plain-btn");
    let plain_in_path = path_of("plain-in");

    // Replayed value with emoji (2 UTF-16 code units, 4 UTF-8 bytes) and backward selection
    // covering "😀b" (UTF-16 offsets anchor=4, focus=1 -> UTF-8 bytes anchor=6, focus=1).
    let typed = "a😀b";
    assert!(rt.web_a11y_action(&json!({
        "kind": "a11y_value",
        "path": &search_path,
        "text": typed,
        "anchor": 4,
        "focus": 1,
        "replay": true,
    })));
    rt.frame(0.0);
    assert_eq!(rt.state.search.text, typed);
    assert_eq!((rt.state.search.anchor, rt.state.search.focus), (6, 1));
    assert!(rt.state.search.focused);
    assert_eq!(rt.state.changes, vec![(typed.to_owned(), true)]);

    // Replayed Enter key triggers on_submit with from_static_replay() == true; live Enter sees false.
    rt.web_key(&json!({ "kind": "key", "key": "Enter", "code": "Enter", "replay": true }));
    rt.frame(0.0);
    rt.web_key(&json!({ "kind": "key", "key": "Enter", "code": "Enter" }));
    rt.frame(0.0);
    assert_eq!(
        rt.state.submits,
        vec![(typed.to_owned(), true), (typed.to_owned(), false)]
    );

    // Replayed press sets from_static_replay() == true; subsequent live press sees false.
    assert!(rt.web_a11y_action(&json!({ "kind": "a11y_press", "path": &submit_path, "replay": true })));
    rt.frame(0.0);
    assert!(rt.web_a11y_action(&json!({ "kind": "a11y_press", "path": &submit_path })));
    rt.frame(0.0);
    assert_eq!(rt.state.presses, vec![("submit", true), ("submit", false)]);

    // Replayed focus moves focus to an unchanged input and restores its selection.
    assert!(rt.web_a11y_action(&json!({
        "kind": "a11y_focus",
        "path": &name_path,
        "anchor": 1,
        "focus": 3,
        "replay": true,
    })));
    rt.frame(0.0);
    assert!(rt.state.name.focused);
    assert_eq!((rt.state.name.anchor, rt.state.name.focus), (1, 3));

    // Replayed focus moves focus to an opted-in button.
    assert!(rt.web_a11y_action(&json!({ "kind": "a11y_focus", "path": &submit_path, "replay": true })));
    rt.frame(0.0);
    assert_eq!(rt.core().kbd.focus.path(), Some(submit_path.as_str()));

    // Non-opted-in and secure elements reject replayed actions.
    assert!(!rt.web_a11y_action(&json!({ "kind": "a11y_press", "path": &plain_btn_path, "replay": true })));
    assert!(!rt.web_a11y_action(&json!({ "kind": "a11y_focus", "path": &plain_btn_path, "replay": true })));
    assert!(!rt.web_a11y_action(&json!({ "kind": "a11y_value", "path": &plain_in_path, "text": "x", "replay": true })));
    let sec_path = search_path.replace("search", "sec-el");
    assert!(!rt.web_a11y_action(&json!({ "kind": "a11y_value", "path": &sec_path, "text": "x", "replay": true })));
    assert!(!rt.web_a11y_action(&json!({ "kind": "a11y_focus", "path": &sec_path, "replay": true })));
    rt.frame(0.0);
    assert_eq!(rt.state.plain_in.text, "must-not-export");
    assert_eq!(rt.state.sec_el.text, "secret-el-value");
    assert_eq!(rt.state.presses.len(), 2);
}
