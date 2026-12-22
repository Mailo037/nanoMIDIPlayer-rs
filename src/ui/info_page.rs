//! Info tab: renders INFO.md (remote, with offline fallback) as styled markdown.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui::prelude::*;
use gpui::{Context, Div, ElementId, FontWeight, Hsla, Image, SharedString, Window, div, img, px};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::RootView;
use super::icons::Icon;
use super::palette::{Kind, Palette};
use super::widgets::*;
use crate::net;

const INFO_URL: &str = "https://raw.githubusercontent.com/NotHammer043/nanoMIDIPlayer/refs/heads/main/api/INFO.md";
const OFFLINE: &str = include_str!("../../assets/INFO-offline.md");

#[derive(Clone, Debug, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub code: bool,
    pub link: Option<String>,
    pub image: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Item(Vec<Span>),
    Code(String),
    Rule,
    Table(Vec<Vec<Vec<Span>>>),
}

pub struct Doc {
    pub blocks: Vec<Block>,
    pub images: HashMap<String, Option<Arc<Image>>>,
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn html_img_src(s: &str) -> Option<String> {
    let lower = s.to_lowercase();
    if !lower.trim_start().starts_with("<img") {
        return None;
    }
    let idx = lower.find("src=\"")? + 5;
    let end = s[idx..].find('"')? + idx;
    Some(s[idx..end].to_string())
}

pub fn parse(md: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut bold = 0;
    let mut link: Option<String> = None;
    let mut image: Option<String> = None;
    let mut heading: Option<u8> = None;
    let mut in_item = false;
    let mut code_block: Option<String> = None;
    let mut table: Option<Vec<Vec<Vec<Span>>>> = None;
    let mut row: Vec<Vec<Span>> = Vec::new();

    let push_text = |spans: &mut Vec<Span>, text: &str, bold: bool, code: bool, link: &Option<String>, image: &Option<String>| {
        if image.is_some() {
            return;
        }
        spans.push(Span { text: text.to_string(), bold, code, link: link.clone(), image: None });
    };

    for event in Parser::new_ext(md, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => heading = Some(level as u8),
            Event::End(TagEnd::Heading(_)) => {
                blocks.push(Block::Heading(heading.take().unwrap_or(1), std::mem::take(&mut spans)));
            }
            Event::Start(Tag::Item) => in_item = true,
            Event::End(TagEnd::Item) => {
                in_item = false;
                if !spans.is_empty() {
                    blocks.push(Block::Item(std::mem::take(&mut spans)));
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if table.is_none() && !spans.is_empty() {
                    let s = std::mem::take(&mut spans);
                    blocks.push(if in_item { Block::Item(s) } else { Block::Paragraph(s) });
                }
            }
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => link = None,
            Event::Start(Tag::Image { dest_url, .. }) => {
                spans.push(Span { image: Some(dest_url.to_string()), link: link.clone(), ..Default::default() });
                image = Some(dest_url.to_string());
            }
            Event::End(TagEnd::Image) => image = None,
            Event::Start(Tag::CodeBlock(_)) => code_block = Some(String::new()),
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code_block.take() {
                    blocks.push(Block::Code(code));
                }
            }
            Event::Start(Tag::Table(_)) => table = Some(Vec::new()),
            Event::End(TagEnd::Table) => {
                if let Some(t) = table.take() {
                    blocks.push(Block::Table(t));
                }
            }
            Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => {
                if let Some(t) = table.as_mut() {
                    t.push(std::mem::take(&mut row));
                }
            }
            Event::End(TagEnd::TableCell) => row.push(std::mem::take(&mut spans)),
            Event::Rule => blocks.push(Block::Rule),
            Event::Text(t) => {
                if let Some(code) = code_block.as_mut() {
                    code.push_str(&t);
                } else {
                    push_text(&mut spans, &t, bold > 0, false, &link, &image);
                }
            }
            Event::Code(t) => push_text(&mut spans, &t, bold > 0, true, &link, &image),
            Event::InlineHtml(h) | Event::Html(h) => {
                if let Some(src) = html_img_src(&h) {
                    spans.push(Span { image: Some(src), link: link.clone(), ..Default::default() });
                } else if h.trim().to_lowercase().starts_with("<br") {
                    spans.push(Span { text: "\n".into(), ..Default::default() });
                } else {
                    let t = strip_html(&h);
                    if !t.trim().is_empty() {
                        push_text(&mut spans, &t, bold > 0, false, &link, &image);
                    }
                }
            }
            Event::SoftBreak => push_text(&mut spans, " ", bold > 0, false, &link, &image),
            Event::HardBreak => spans.push(Span { text: "\n".into(), ..Default::default() }),
            _ => {}
        }
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
    blocks
}

impl RootView {
    pub fn load_info(&self) {
        let info = self.info.clone();
        let version = self.info_version.clone();
        std::thread::spawn(move || {
            let md = net::get_text(INFO_URL).unwrap_or_else(|e| {
                log::warn!("Failed to fetch remote INFO.md: {e}");
                OFFLINE.to_string()
            });
            let blocks = parse(&md);
            let urls: Vec<String> = blocks
                .iter()
                .flat_map(|b| match b {
                    Block::Heading(_, s) | Block::Paragraph(s) | Block::Item(s) => s.clone(),
                    Block::Table(rows) => rows.iter().flatten().flatten().cloned().collect(),
                    _ => Vec::new(),
                })
                .filter_map(|s| s.image)
                .collect();
            *info.lock() = Some(Doc { blocks, images: HashMap::new() });
            version.fetch_add(1, Ordering::Release);
            for url in urls {
                let info = info.clone();
                let version = version.clone();
                std::thread::spawn(move || {
                    let image = net::get_bytes(&url).ok().and_then(|bytes| {
                        let format = crate::theme::sniff_format(&bytes)?;
                        Some(Arc::new(Image::from_bytes(format, bytes)))
                    });
                    if let Some(doc) = info.lock().as_mut() {
                        doc.images.insert(url, image);
                    }
                    version.fetch_add(1, Ordering::Release);
                });
            }
        });
    }

    fn spans(&self, p: &Palette, spans: &[Span], size: f32, color: Hsla, images: &HashMap<String, Option<Arc<Image>>>, id_base: &mut u64) -> Div {
        // Images inside table cells are small avatars/badges in INFO.md.
        let in_table = size < 13.0;
        let mut d = div().flex().flex_wrap().items_end();
        for span in spans {
            if let Some(url) = &span.image {
                if let Some(Some(image)) = images.get(url) {
                    *id_base += 1;
                    let mut el = div()
                        .id(ElementId::NamedInteger("md-img".into(), *id_base))
                        .mr(px(4.))
                        .child(if in_table {
                            img(image.clone()).w(px(20.)).h(px(20.))
                        } else {
                            img(image.clone()).max_w(px(360.)).max_h(px(120.))
                        });
                    if let Some(link) = span.link.clone() {
                        el = el.cursor_pointer().on_click(move |_, _, _| net::open_url(&link));
                    }
                    d = d.child(el);
                }
                continue;
            }
            let span_color: Hsla = if span.link.is_some() { p.accent_soft } else { color };
            let mut words = span.text.split(' ').peekable();
            while let Some(word) = words.next() {
                if word == "\n" {
                    d = d.child(div().w_full());
                    continue;
                }
                // The space stays with the word before it, so wrapped lines start at the edge.
                let text = if words.peek().is_some() { format!("{word} ") } else { word.to_string() };
                if text.is_empty() {
                    continue;
                }
                *id_base += 1;
                let mut w = div()
                    .id(ElementId::NamedInteger("md-w".into(), *id_base))
                    .text_size(px(size))
                    .line_height(px(size + 6.0))
                    .text_color(span_color)
                    .whitespace_nowrap()
                    .when(span.bold, |d| d.font_weight(FontWeight::BOLD))
                    .when(span.code, |d| d.bg(p.s2).rounded(px(R_SM)).px(px(4.)))
                    .child(SharedString::from(text));
                if let Some(link) = span.link.clone() {
                    w = w.cursor_pointer().on_click(move |_, _, _| net::open_url(&link));
                }
                d = d.child(w);
            }
        }
        d
    }

    /// Explains that this is a Rust fork and links to both repositories.
    fn fork_note(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let link = |id: &'static str, label: &'static str, url: &'static str| {
            self.action(p, id, Kind::Neutral, Some(Icon::External), label, true, cx, move |_, _, _| net::open_url(url))
        };
        self.card(p)
            .p(px(20.))
            .child(self.heading(p, "About this version"))
            .child(paragraph(
                &self.theme,
                "This is an unofficial version of nanoMIDIPlayer, rebuilt in Rust. Report problems with it on its own page, not to the original project.\n\
                 The original app, the MIDI Hub and the community are the work of NotHammer043 and the nanoMIDI team.",
                13.0,
                p.t2,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(link("fork-repo", "This version", super::FORK_REPO))
                    .child(link("fork-issues", "Report a problem", "https://github.com/Mailo037/nanoMIDIPlayer-rs/issues"))
                    .child(link("fork-original", "Original app", super::UPSTREAM_REPO)),
            )
    }

    fn info_block(&self, p: &Palette, block: &Block, images: &HashMap<String, Option<Arc<Image>>>, id: &mut u64) -> Option<Div> {
        Some(match block {
            Block::Heading(level, s) => {
                let size = if *level <= 1 { 22.0 } else { 15.0 };
                self.spans(p, s, size, p.t1, images, id).font_weight(FontWeight::BOLD).pt(px(12.))
            }
            Block::Paragraph(s) => self.spans(p, s, 13.0, p.t1, images, id),
            Block::Item(s) => div()
                .flex()
                .gap(px(8.))
                .child(div().text_size(px(13.)).line_height(px(19.)).text_color(p.t2).child("•"))
                .child(self.spans(p, s, 13.0, p.t1, images, id).flex_1()),
            Block::Code(code) => div()
                .bg(p.s1)
                .rounded(px(R))
                .px(px(16.))
                .py(px(12.))
                .font_family(self.theme.font.clone())
                .font_weight(FontWeight::NORMAL)
                .text_size(px(12.))
                .text_color(p.t1)
                .child(SharedString::from(code.trim_end().to_string())),
            // Space separates the parts, not lines.
            Block::Rule => return None,
            Block::Table(rows) => {
                let mut table = div().flex().flex_col().rounded(px(R)).bg(p.s1).px(px(8.)).py(px(4.));
                for (ri, row) in rows.iter().enumerate() {
                    let width = gpui::relative(1.0 / row.len().max(1) as f32);
                    let color = if ri == 0 { p.t2 } else { p.t1 };
                    table = table.child(
                        div()
                            .flex()
                            .children(row.iter().map(|cell| div().w(width).px(px(8.)).py(px(6.)).child(self.spans(p, cell, 12.0, color, images, id)))),
                    );
                }
                table
            }
        })
    }

    pub fn info_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette("Settings");
        let mut parts = vec![self.fork_note(&p, cx)];
        match self.info.lock().as_ref() {
            None => parts.push(self.hint(&p, "Loading the help")),
            Some(doc) => {
                let mut id = 0u64;
                let blocks = doc.blocks.iter().filter_map(|b| self.info_block(&p, b, &doc.images, &mut id));
                parts.push(div().px(px(4.)).flex().flex_col().gap(px(10.)).font_weight(FontWeight::MEDIUM).children(blocks.collect::<Vec<_>>()));
            }
        }
        self.page("info-scroll", &p, &self.info_scroll, parts)
    }
}
