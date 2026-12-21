use super::*;

/// 解析结构的轻量断言辅助：把文档块数 / 段落文本暴露给测试。
fn plain_doc(source: &str) -> String {
    fn collect_blocks(blocks: &[Block], out: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Heading(level, inlines) => out.push(format!("h{level}:{}", plain(inlines))),
                Block::Para(inlines) => out.push(plain(inlines)),
                Block::Code { info, text } => out.push(format!("code[{info}]:{text}")),
                Block::Quote(inner) => collect_blocks(inner, out),
                Block::List { ordered, items } => {
                    for item in items {
                        collect_blocks(item, out);
                    }
                    out.push(format!("list:{}:{}", ordered, items.len()));
                }
                Block::Table { head, rows } => {
                    out.push(format!(
                        "table:{}:{}:{}",
                        head.len(),
                        rows.len(),
                        head.first()
                            .map(|cells| cell_text(cells))
                            .unwrap_or_default()
                    ));
                }
                Block::Rule => out.push("rule".to_owned()),
                Block::Raw(text) => out.push(format!("raw:{text}")),
            }
        }
    }
    let doc = MarkdownDoc::parse(source);
    let mut out = Vec::new();
    collect_blocks(&doc.blocks, &mut out);
    out.join("|")
}

#[test]
fn parses_gfm_blocks_including_tight_lists_and_tables() {
    let source = r#"# 一级标题

## 二级标题 **粗体**

段落含 `code`、[链接](https://example.com) 与 ~~删除线~~。

- 第一项
- [x] 已完成
- [ ] 待办

1. 有序一
2. 有序二

> 引用块

| 供应商 | 协议 |
| --- | --- |
| OpenAI | `openai-chat` |

![示意图](https://example.com/a.png)

---

<div>html</div>
"#;
    let text = plain_doc(source);
    assert!(text.contains("h1:一级标题"), "{text}");
    assert!(text.contains("h2:二级标题 粗体"), "{text}");
    assert!(text.contains("段落含 code、链接 与 删除线。"), "{text}");
    assert!(text.contains("第一项"), "紧凑列表不丢行: {text}");
    assert!(text.contains("已完成"), "{text}");
    assert!(text.contains("☑"), "{text}");
    assert!(text.contains("☐"), "{text}");
    assert!(text.contains("list:true:2"), "{text}");
    assert!(text.contains("list:false:3"), "{text}");
    assert!(text.contains("引用块"), "{text}");
    assert!(text.contains("table:2:1:供应商"), "{text}");
    assert!(text.contains("rule"), "{text}");
    assert!(
        text.contains("raw:<div>html</div>"),
        "HTML 块降级为原文: {text}"
    );
    // 图片不产生远程资源，只保留替代文本；行内 code 原文保留。
    let doc = MarkdownDoc::parse("看图 ![示意图](https://example.com/a.png) 与 $E=mc^2$");
    let Block::Para(inlines) = &doc.blocks[0] else {
        panic!("段落");
    };
    let rendered = plain(inlines);
    assert!(rendered.contains("示意图"), "{rendered}");
    assert!(rendered.contains("E=mc^2"), "公式降级原文: {rendered}");
    assert!(
        !rendered.contains("example.com/a.png"),
        "图片 URL 不进文本: {rendered}"
    );
}

#[test]
fn image_label_only_shows_alt_text() {
    assert_eq!(image_label("示意图"), "[示意图]");
    assert_eq!(image_label("  "), "[image]");
}

#[test]
fn empty_document_has_no_blocks() {
    let doc = MarkdownDoc::parse("");
    assert!(doc.is_empty());
}
