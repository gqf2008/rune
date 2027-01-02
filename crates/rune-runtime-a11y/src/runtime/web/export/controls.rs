//! Interactive native control export for `El::static_interactive()` elements in a static
//! `[data-rune-static]` first frame (`<button>`, `<input>`, and `<textarea>`).

use std::borrow::Cow;

use super::super::{Node, RuntimeCore, Style};
#[allow(unused_imports)]
use super::super::ext::*;
use super::{ExportNode, css, page, write_escaped};
use crate::a11y::roles;

/// HTML void elements emitted by the static exporter (no closing tag or children).
#[inline]
pub(super) fn is_void_tag(tag: &str) -> bool {
    matches!(tag, "img" | "input")
}

/// Whether non-input node `n` should export as a native `<button type="button">`.
#[inline]
pub(super) fn is_button(n: &Node, in_interactive: bool) -> bool {
    !in_interactive
        && !n.is_secure()
        && n.a11y.static_interactive()
        && (n.role() == "button"
            || n.handlers.on_press.is_some()
            || roles::web_control_role(n.role()).is_some())
}

/// Appends `type="button"`, `data-rune-key`, optional ARIA control role, and disabled state for an
/// exported interactive `<button>`. Returns `true` when an explicit `role` attribute was emitted.
///
/// Boolean attributes always use `=""` so `page.rs`'s `name="value"` attribute scanner handles
/// them uniformly across breakpoints.
pub(super) fn write_button_attrs(core: &RuntimeCore, i: usize, attrs: &mut String) -> bool {
    let n = core.tree.node(i);
    attrs.push_str(" type=\"button\" data-rune-key=\"");
    write_escaped(attrs, &n.path);
    attrs.push('"');
    let mut has_role = false;
    if n.role() != "button"
        && let Some(role) = roles::web_control_role(n.role())
    {
        attrs.push_str(" role=\"");
        attrs.push_str(role);
        attrs.push('"');
        has_role = true;
    }
    if core.node_disabled(i) {
        if n.a11y.disabled_pressable() {
            attrs.push_str(" aria-disabled=\"true\"");
        } else {
            attrs.push_str(" disabled=\"\"");
        }
    }
    has_role
}

/// Exports a visible, non-secure, `El::static_interactive()` text field as a native `<input>` or
/// `<textarea>` carrying `data-rune-key`, placeholder, accessible label, and current value.
///
/// Callers must already have excluded `n.is_secure()` and `inp.edit.is_secure()`.
pub(super) fn export_input(
    core: &RuntimeCore,
    i: usize,
    inp: &crate::el::InputSpec,
    depth: usize,
    root_box: css::RootBox,
    style: &Style,
    writer: &mut page::BoundedWriter,
) -> Result<ExportNode, usize> {
    let n = core.tree.node(i);
    let tag: &'static str = if inp.single_line { "input" } else { "textarea" };
    let mut attrs = String::new();
    if tag == "input" {
        let kind = if n.role() == "searchbox" { "search" } else { "text" };
        attrs.push_str(" type=\"");
        attrs.push_str(kind);
        attrs.push('"');
    }
    attrs.push_str(" data-rune-key=\"");
    write_escaped(&mut attrs, &n.path);
    attrs.push('"');
    if !inp.placeholder.is_empty() {
        attrs.push_str(" placeholder=\"");
        write_escaped(&mut attrs, &inp.placeholder);
        attrs.push('"');
    }
    let label = n.label.as_deref().filter(|s| !s.trim().is_empty());
    let help_label = label.is_none().then(|| core.a11y_help_name(i)).flatten();
    if let Some(l) = label.or(help_label.as_deref()) {
        attrs.push_str(" aria-label=\"");
        write_escaped(&mut attrs, l);
        attrs.push('"');
    }
    if core.node_disabled(i) {
        attrs.push_str(" disabled=\"\"");
    }
    if core.is_node_read_only(i) {
        attrs.push_str(" readonly=\"\"");
    }
    if !n.a11y.hidden
        && let Some(ti) = n.a11y.more.as_deref().and_then(|m| m.test_id.as_deref()).filter(|s| !s.is_empty())
    {
        attrs.push(' ');
        attrs.push_str(core.test_id_attribute());
        attrs.push_str("=\"");
        write_escaped(&mut attrs, ti);
        attrs.push('"');
    }
    if n.a11y.hidden {
        attrs.push_str(" aria-hidden=\"true\"");
    }
    writer.reserve(super::export_shell_min_bytes(tag, depth, attrs.len()))?;

    let mut inner = String::new();
    let redacted = n.text_spec().is_some_and(|t| t.redacted);
    if !redacted {
        let val = inp.edit.display_plain();
        if !val.is_empty() {
            if tag == "input" {
                writer.push_str(&mut attrs, " value=\"")?;
                writer.push_escaped(&mut attrs, &val)?;
                writer.push(&mut attrs, '"')?;
            } else {
                writer.push_escaped(&mut inner, &val)?;
            }
        }
    }

    let mut decls = css::layout(style, root_box);
    let fallback_h = if !matches!(root_box, css::RootBox::Child) {
        None
    } else if let Some((h, css_val)) = super::input_fallback_min_height(style, n.text_spec()) {
        decls.push(("min-height", css_val));
        Some(h)
    } else {
        None
    };
    let paint_size = (
        super::public_box_dim(
            style.size.width.into_raw(),
            style.min_size.width.into_raw(),
            style.max_size.width.into_raw(),
        ),
        super::public_box_dim(
            style.size.height.into_raw(),
            style.min_size.height.into_raw(),
            style.max_size.height.into_raw(),
        )
        .max(fallback_h.unwrap_or(0.0)),
    );
    css::paint(&n.vis, paint_size, core.host.system_reduced_transparency, &mut decls);
    if let Some(spec) = n.text_spec().filter(|t| !t.redacted) {
        css::text(spec, &mut decls);
    }
    Ok(ExportNode {
        path: n.path.to_string(),
        depth,
        tag,
        attrs: Cow::Owned(attrs),
        inner,
        decls,
        width: 0.0,
        text: false,
    })
}
