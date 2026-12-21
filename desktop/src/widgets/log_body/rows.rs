use super::state::TreeRow;
use super::*;

// ---------------------------------------------------------------------------
// 派生树行
// ---------------------------------------------------------------------------

pub(super) fn build_rows(
    view: &LogBodyViewMeta,
    expanded: &BTreeSet<String>,
    children: &HashMap<String, LogBodyChildrenBatch>,
) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    let Some(root) = view.root.as_ref() else {
        return rows;
    };
    if root.container.is_none() {
        if let Some(primitive) = root.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: "$".to_owned(),
                depth: 0,
                key: None,
                primitive,
                trailing_comma: false,
            });
        }
        return rows;
    }
    push_container(&mut rows, "$", 0, None, root, expanded, children);
    rows
}

pub(super) fn push_container(
    rows: &mut Vec<TreeRow>,
    path: &str,
    depth: usize,
    key: Option<(String, bool)>,
    descriptor: &LogBodyValueDescriptor,
    expanded: &BTreeSet<String>,
    children: &HashMap<String, LogBodyChildrenBatch>,
) {
    let Some(container) = descriptor.container.as_ref() else {
        if let Some(primitive) = descriptor.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: path.to_owned(),
                depth,
                key,
                primitive,
                trailing_comma: false,
            });
        }
        return;
    };
    let open = container.count > 0 && expanded.contains(path);
    rows.push(TreeRow::Container {
        path: path.to_owned(),
        depth,
        key,
        array: container.array,
        open,
        summary: container.summary.clone(),
        empty: container.count == 0,
        trailing_comma: false,
    });
    if !open {
        return;
    }
    let Some(batch) = children.get(path) else {
        rows.push(TreeRow::Close {
            depth,
            array: container.array,
        });
        return;
    };
    let last = batch.entries.len().saturating_sub(1);
    for (index, entry) in batch.entries.iter().enumerate() {
        let trailing = index < last || batch.has_more;
        let child_key = Some((entry.key.clone(), entry.kind.as_str() == "index"));
        if entry.container.is_some() {
            // 展开的容器子项：递归（自身展开时会在末尾补 Close）。展开容器的
            // open 行与 Close 行沿用旧版不跟尾逗号；折叠态才带逗号。
            let start = rows.len();
            let descriptor = LogBodyValueDescriptor {
                container: entry.container.clone(),
                primitive: entry.primitive.clone(),
            };
            push_container(
                rows,
                &entry.path,
                depth + 1,
                child_key,
                &descriptor,
                expanded,
                children,
            );
            if !nesting_open(entry, expanded)
                && let Some(TreeRow::Container { trailing_comma, .. }) = rows[start..].first_mut()
            {
                *trailing_comma = trailing;
            }
        } else if let Some(primitive) = entry.primitive.clone() {
            rows.push(TreeRow::Primitive {
                path: entry.path.clone(),
                depth: depth + 1,
                key: child_key,
                primitive,
                trailing_comma: trailing,
            });
        }
    }
    if batch.has_more {
        rows.push(TreeRow::More {
            path: path.to_owned(),
            depth: depth + 1,
            remaining: batch.total.saturating_sub(batch.entries.len()),
        });
    }
    rows.push(TreeRow::Close {
        depth,
        array: container.array,
    });
}

pub(super) fn nesting_open(entry: &LogBodyNodeEntry, expanded: &BTreeSet<String>) -> bool {
    entry
        .container
        .as_ref()
        .is_some_and(|container| container.count > 0 && expanded.contains(&entry.path))
}

pub(super) fn push_key(
    rt: &mut RichTextUi<'_, '_, String>,
    key: &(String, bool),
    theme: &cpui::Theme,
) {
    if key.1 {
        rt.text(key.0.clone())
            .mono()
            .text_color(theme.muted_foreground);
    } else {
        rt.text(serde_json::to_string(&key.0).unwrap_or_default())
            .mono()
            .text_color(theme.accent);
    }
    rt.text(": ").mono();
}

pub(super) fn push_primitive(
    rt: &mut RichTextUi<'_, '_, String>,
    path: &str,
    primitive: &LogBodyPrimitiveInfo,
    override_value: Option<&LogBodyStringResult>,
    theme: &cpui::Theme,
) {
    match primitive.kind {
        LogBodyPrimitiveKind::String => match override_value {
            Some(result) => {
                rt.text(result.display.clone())
                    .mono()
                    .text_color(theme.success);
                if result.truncated {
                    rt.text(format!(" ({})", "truncated")).mono().muted();
                }
            }
            None => {
                rt.text(primitive.display.clone())
                    .mono()
                    .text_color(theme.success);
                if primitive.truncated {
                    let shown = primitive.display.encode_utf16().count();
                    let more = primitive.full_length.saturating_sub(shown);
                    rt.link(format!("… (+{more})"), format!("str:{path}"))
                        .mono()
                        .text_color(theme.muted_foreground);
                }
            }
        },
        LogBodyPrimitiveKind::Number => {
            rt.text(primitive.display.clone())
                .mono()
                .text_color(theme.warning);
        }
        LogBodyPrimitiveKind::Boolean => {
            rt.text(primitive.display.clone())
                .mono()
                .text_color(theme.accent);
        }
        LogBodyPrimitiveKind::Null => {
            rt.text("null").mono().text_color(theme.muted_foreground);
        }
        LogBodyPrimitiveKind::Other => {
            rt.text(primitive.display.clone()).mono();
        }
    }
}
