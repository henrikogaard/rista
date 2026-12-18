//! A local preview. A draft never changes GPUI's process-wide theme.
use super::pair::{color, contrast};
use crate::settings::Language;
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::StyledExt;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;

pub fn note(
    variant: &Value,
    fallback: &Value,
    lang: Language,
    compact: bool,
    cx: &App,
) -> impl IntoElement {
    let c = |key| color(variant, key, fallback);
    let bg = c("group_box.background");
    let fg = c("foreground");
    let sidebar = c("sidebar.background");
    let edge = c("border");
    let block = c("rista.code");
    let heading = lang.text("North of Ålesund", "Nord for Ålesund");
    let note = c("rista.callout");
    let selection = c("selection");
    let t = |en, no| lang.text(en, no);
    let sample = h_flex()
        .w_full()
        .flex_1()
        .min_h_0()
        .items_stretch()
        .border_1()
        .border_color(edge)
        .rounded_md()
        .overflow_hidden()
        .bg(bg)
        .text_color(fg)
        .text_caption()
        .when(!compact, |row| {
            row.child(
                v_flex()
                    .w(px(112.))
                    .p_2()
                    .gap_2()
                    .bg(sidebar)
                    .border_r_1()
                    .border_color(edge)
                    .text_color(c("sidebar.foreground"))
                    .child(div().px_1().font_semibold().child(t("Journal", "Dagbok")))
                    .child(
                        div()
                            .p_1()
                            .bg(selection)
                            .rounded_sm()
                            .text_color(fg)
                            .child(t("Field notes", "Feltnotater")),
                    )
                    .child(div().px_1().child(t("Routes", "Ruter")))
                    .child(div().px_1().child(t("Reading", "Leseliste"))),
            )
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .px_3()
                        .py_2()
                        .bg(c("background"))
                        .border_b_1()
                        .border_color(edge)
                        .justify_between()
                        .child(t("Field notes.md", "Feltnotater.md"))
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(c("primary.background"))
                                .text_color(c("primary.foreground"))
                                .child(t("Edit", "Rediger")),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .id("sample-note")
                        .overflow_y_scroll()
                        .p_4()
                        .gap_3()
                        .text_size(px(13.))
                        .child(div().text_size(px(18.)).font_semibold().child(heading))
                        .child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .child(t("Take the", "Ta"))
                                .child(
                                    div()
                                        .text_color(c("link"))
                                        .underline()
                                        .child(t("morning ferry", "morgenferga")),
                                )
                                .child(t("to", "til"))
                                .child(
                                    div()
                                        .bg(c("warning.background").opacity(0.35))
                                        .child("Giske."),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().text_color(c("rista.tag")).child(t("#coast", "#kyst")))
                                .child(div().bg(selection).child(t("Early June", "Tidlig i juni"))),
                        )
                        .child(
                            div()
                                .rounded(cx.theme().radius)
                                .px_2()
                                .py_1()
                                .bg(note.opacity(0.10))
                                .child(t("Note · Pack a windbreaker.", "Merk · Ta med vindjakke.")),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .p_2()
                                .bg(block)
                                .rounded_sm()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(
                                    div()
                                        .text_color(c("syntax.comment"))
                                        .child(t("// distance in km", "// avstand i km")),
                                )
                                .child(
                                    h_flex()
                                        .child(div().text_color(c("syntax.keyword")).child("let "))
                                        .child("km")
                                        .child(div().text_color(c("syntax.operator")).child(" = "))
                                        .child(div().text_color(c("syntax.number")).child("12")),
                                )
                                .child(
                                    h_flex()
                                        .child(div().text_color(c("syntax.function")).child("log"))
                                        .child("(")
                                        .child(
                                            div().text_color(c("syntax.string")).child("\"Giske\""),
                                        )
                                        .child(")"),
                                ),
                        ),
                ),
        );
    let metrics = [
        (t("Text", "Tekst"), contrast(fg, bg)),
        (t("Link", "Lenke"), contrast(c("link"), bg)),
        (
            t("Accent", "Aksent"),
            contrast(c("primary.foreground"), c("primary.background")),
        ),
        (t("Code", "Kode"), contrast(c("syntax.keyword"), block)),
    ];
    // The reminder only appears when a pair falls short.
    let low = metrics.iter().any(|(_, ratio)| *ratio < 4.5);
    v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .gap_2()
        .child(sample)
        .child(
            h_flex()
                .flex_shrink_0()
                .w_full()
                .text_caption()
                .flex_wrap()
                .gap_x_3()
                .gap_y_1()
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("Contrast", "Kontrast")),
                )
                .children(metrics.into_iter().map(|(label, ratio)| {
                    div()
                        .when(ratio < 4.5, |v| v.text_color(cx.theme().warning))
                        .child(format!(
                            "{label} {:.1}∶1{}",
                            ratio,
                            if ratio < 4.5 { " !" } else { "" }
                        ))
                }))
                .when(low, |row| {
                    row.child(div().text_color(cx.theme().warning).child(t(
                        "Aim for 4.5∶1 or more for small text.",
                        "Sikt mot minst 4,5∶1 for liten tekst.",
                    )))
                }),
        )
}
