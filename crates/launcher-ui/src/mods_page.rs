use std::sync::Mutex;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use launcher_core::{ModEntry, ModList, ModSide, Progress, fetch_mods};

use crate::LauncherApp;
use crate::components::{display, panel, primary_button, secondary_button, sub_tab, sub_tab_bar};
use crate::theme::{self, color};

pub enum ModsState {
    Idle,
    Loading(SharedString),
    Loaded(ModList),
    Failed(SharedString),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModFilter {
    Mods,
    OnYourPc,
    ServerOnly,
    Libraries,
}

impl ModFilter {
    const ALL: [ModFilter; 4] = [
        ModFilter::Mods,
        ModFilter::OnYourPc,
        ModFilter::ServerOnly,
        ModFilter::Libraries,
    ];

    fn label(self) -> &'static str {
        match self {
            ModFilter::Mods => "Mods",
            ModFilter::OnYourPc => "No seu PC",
            ModFilter::ServerOnly => "Só no servidor",
            ModFilter::Libraries => "Bibliotecas",
        }
    }

    fn id(self) -> &'static str {
        match self {
            ModFilter::Mods => "filter-mods",
            ModFilter::OnYourPc => "filter-pc",
            ModFilter::ServerOnly => "filter-server",
            ModFilter::Libraries => "filter-libs",
        }
    }

    fn matches(self, entry: &ModEntry) -> bool {
        match self {
            ModFilter::Mods => !entry.library,
            ModFilter::OnYourPc => entry.side != ModSide::Server,
            ModFilter::ServerOnly => entry.side == ModSide::Server,
            ModFilter::Libraries => entry.library,
        }
    }
}

fn side_label(side: ModSide) -> &'static str {
    match side {
        ModSide::Client => "Só no seu PC",
        ModSide::Server => "Só no servidor",
        ModSide::Both => "PC e servidor",
    }
}

fn badge(text: &'static str, highlighted: bool) -> Div {
    let (bg, fg) = if highlighted {
        (theme::ACCENT_SOFT, theme::ACCENT_HOVER)
    } else {
        (theme::SURFACE_RAISED, theme::TEXT_MUTED)
    };
    div()
        .flex_none()
        .px_2()
        .py(px(2.0))
        .rounded(theme::RADIUS)
        .bg(color(bg))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(fg))
        .child(text)
}

impl LauncherApp {
    pub fn load_mods(&mut self, cx: &mut Context<Self>) {
        if matches!(self.mods, ModsState::Loading(_)) {
            return;
        }
        self.mods = ModsState::Loading("Buscando o modpack...".into());

        let (sender, mut receiver) = mpsc::unbounded::<Progress>();
        let task = cx.background_executor().spawn(async move {
            let sender = Mutex::new(sender);
            fetch_mods(&|progress| {
                if let Ok(sender) = sender.lock() {
                    let _ = sender.unbounded_send(progress);
                }
            })
        });

        cx.spawn(async move |this, cx| {
            while let Some(progress) = receiver.next().await {
                let text: SharedString = match progress {
                    Progress::Step(text) => text.into(),
                    Progress::Reading { done, total } => {
                        format!("Lendo os mods ({done}/{total})...").into()
                    }
                    Progress::Downloading { .. } => continue,
                };
                this.update(cx, |this, cx| {
                    this.mods = ModsState::Loading(text);
                    cx.notify();
                })
                .ok();
            }
            let result = task.await;
            this.update(cx, |this, cx| {
                this.mods = match result {
                    Ok(list) => ModsState::Loaded(list),
                    Err(error) => ModsState::Failed(format!("{error:#}").into()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn mods_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let list = match &self.mods {
            ModsState::Loaded(list) => Some(list),
            _ => None,
        };

        let filters = ModFilter::ALL.map(|filter| {
            let count = list.map(|list| list.mods.iter().filter(|m| filter.matches(m)).count());
            let label = match count {
                Some(count) => format!("{} ({count})", filter.label()),
                None => filter.label().to_string(),
            };
            sub_tab(filter.id(), label, self.mod_filter == filter).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.mod_filter = filter;
                    cx.notify();
                },
            ))
        });

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(sub_tab_bar().children(filters))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .p_6()
                    .child(self.mods_header(list, cx))
                    .child(self.mods_body(cx)),
            )
    }

    fn mods_header(&self, list: Option<&ModList>, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = match list {
            Some(list) => {
                let libraries = list.mods.iter().filter(|m| m.library).count();
                let mut parts = vec![format!("Minecraft {}", list.minecraft)];
                if let Some(fabric) = &list.fabric {
                    parts.push(format!("Fabric {fabric}"));
                }
                if let Some(version) = &list.pack_version {
                    parts.push(format!("pack {version}"));
                }
                parts.push(format!(
                    "{} mods + {libraries} bibliotecas",
                    list.mods.len() - libraries
                ));
                parts.join("  ·  ")
            }
            None => "Os mods que todo mundo do servidor usa.".to_string(),
        };

        div()
            .flex()
            .items_end()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Mods do PaulinSMP"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(color(theme::TEXT_MUTED))
                            .child(summary),
                    ),
            )
            .child(
                secondary_button("mods-refresh", "Atualizar lista").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.load_mods(cx);
                        cx.notify();
                    },
                )),
            )
    }

    fn mods_body(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        match &self.mods {
            ModsState::Idle | ModsState::Loading(_) => {
                let text = match &self.mods {
                    ModsState::Loading(text) => text.clone(),
                    _ => "Carregando...".into(),
                };
                panel()
                    .items_center()
                    .py_10()
                    .child(display("Carregando").text_size(px(24.0)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(color(theme::TEXT_MUTED))
                            .child(text),
                    )
                    .into_any_element()
            }
            ModsState::Failed(error) => panel()
                .items_center()
                .py_10()
                .child(display("Não deu pra carregar").text_size(px(24.0)))
                .child(
                    div()
                        .text_sm()
                        .text_color(color(theme::TEXT_MUTED))
                        .child(error.clone()),
                )
                .child(
                    primary_button("mods-retry", "Tentar de novo")
                        .mt_2()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_mods(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            ModsState::Loaded(list) => {
                let rows = list
                    .mods
                    .iter()
                    .filter(|entry| self.mod_filter.matches(entry))
                    .enumerate()
                    .map(|(index, entry)| mod_row(index, entry, cx));
                div()
                    .id("mods-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .overflow_y_scroll()
                    .children(rows)
                    .into_any_element()
            }
        }
    }
}

fn mod_row(index: usize, entry: &ModEntry, cx: &mut Context<LauncherApp>) -> gpui::Stateful<Div> {
    let url = entry.page_url();
    let clickable = url.is_some();
    div()
        .id(("mod", index))
        .flex()
        .flex_none()
        .items_center()
        .gap_4()
        .px_4()
        .py_3()
        .rounded(theme::RADIUS_LG)
        .border_1()
        .border_color(color(theme::BORDER))
        .bg(color(theme::SURFACE))
        .when(clickable, |row| {
            row.cursor_pointer()
                .hover(|style| style.bg(color(theme::SURFACE_HOVER)))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(color(theme::TEXT_MUTED))
                        .truncate()
                        .child(
                            entry
                                .description
                                .clone()
                                .unwrap_or_else(|| entry.filename.clone()),
                        ),
                ),
        )
        .when(entry.library, |row| row.child(badge("Biblioteca", false)))
        .child(badge(side_label(entry.side), entry.side == ModSide::Server))
        .when_some(url, |row, url| {
            row.on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
        })
}
