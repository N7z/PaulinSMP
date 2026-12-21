#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod components;
mod theme;

use components::{
    bottom_bar, brand, display, nav_tab, panel, play_button, primary_button, secondary_button,
    section_label, selectable_card, sub_tab, sub_tab_bar, top_bar,
};
use std::sync::Mutex;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, Bounds, Context, FontWeight, PathPromptOptions, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, relative, size,
};
use gpui_platform::application;
use launcher_core::{
    Config, DetectedLauncher, LauncherKind, Prepared, Progress, detect_all, from_manual_path,
    launch, prepare,
};
use theme::color;

struct LauncherApp {
    found: Vec<DetectedLauncher>,
    config: Config,
    status: SharedString,
    busy: bool,
    progress: Option<f32>,
}

impl LauncherApp {
    fn new() -> Self {
        let mut app = Self {
            found: Vec::new(),
            config: Config::load(),
            status: "".into(),
            busy: false,
            progress: None,
        };
        app.rescan();
        app
    }

    fn rescan(&mut self) {
        self.found = detect_all();

        if let Some(selected) = &self.config.selected {
            if !selected.still_exists() {
                self.config.selected = None;
                self.save();
            } else if !self.found.contains(selected) {
                self.found.push(selected.clone());
            }
        }

        if self.config.selected.is_none() && self.found.len() == 1 {
            self.select(self.found[0].clone());
        }

        self.status = match self.found.len() {
            0 => "Nenhum launcher encontrado. Use \"Escolher manualmente\".".into(),
            1 => "1 launcher encontrado.".into(),
            n => format!("{n} launchers encontrados.").into(),
        };
    }

    fn select(&mut self, launcher: DetectedLauncher) {
        self.config.selected = Some(launcher);
        self.save();
    }

    fn save(&mut self) {
        if let Err(error) = self.config.save() {
            self.status = format!("Não deu pra salvar a config: {error}").into();
        }
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(launcher) = self.config.selected.clone() else {
            self.status = "Escolha um launcher primeiro.".into();
            return;
        };
        self.busy = true;
        self.progress = None;
        self.status = "Preparando...".into();

        let (sender, mut receiver) = mpsc::unbounded::<Progress>();
        let worker_launcher = launcher.clone();
        let task = cx.background_executor().spawn(async move {
            let sender = Mutex::new(sender);
            prepare(&worker_launcher, &|progress| {
                if let Ok(sender) = sender.lock() {
                    let _ = sender.unbounded_send(progress);
                }
            })
        });

        cx.spawn(async move |this, cx| {
            while let Some(progress) = receiver.next().await {
                this.update(cx, |this, cx| {
                    this.apply_progress(progress);
                    cx.notify();
                })
                .ok();
            }
            let result = task.await;
            this.update(cx, |this, cx| {
                this.finish(&launcher, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_progress(&mut self, progress: Progress) {
        match progress {
            Progress::Step(text) => {
                self.status = text.into();
                self.progress = None;
            }
            Progress::Reading { done, total } => {
                self.status = format!("Conferindo o modpack ({done}/{total})...").into();
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
            Progress::Downloading { done, total, name } => {
                self.status = format!("Baixando {done}/{total}: {name}").into();
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
        }
    }

    fn finish(&mut self, launcher: &DetectedLauncher, result: anyhow::Result<Prepared>) {
        self.busy = false;
        self.progress = None;
        let prepared = match result {
            Ok(prepared) => prepared,
            Err(error) => {
                self.status = format!("Erro: {error:#}").into();
                return;
            }
        };
        let address = prepared.remote.server_address.as_str();
        self.status = match launch(launcher, Some(address)) {
            Ok(()) => match launcher.kind {
                LauncherKind::Prism => format!("Tudo certo! Abrindo o Prism e entrando em {address}...").into(),
                LauncherKind::Official => {
                    "Tudo certo! Escolha o perfil PaulinSMP no launcher e clique em Jogar.".into()
                }
            },
            Err(error) => format!("Mods prontos, mas não deu pra abrir o launcher: {error}").into(),
        };
    }

    fn pick_manually(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Escolher launcher".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(exe) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                let launcher = from_manual_path(exe);
                if !this.found.contains(&launcher) {
                    this.found.push(launcher.clone());
                }
                this.status = format!("{} adicionado.", launcher.kind.label()).into();
                this.select(launcher);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl LauncherApp {
    fn launcher_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.found.is_empty() {
            return panel()
                .items_center()
                .py_10()
                .child(display("Nenhum launcher").text_size(px(26.0)))
                .child(div().text_sm().text_color(color(theme::TEXT_MUTED)).child(
                    "Instale o Minecraft Launcher ou o Prism, ou escolha o executável manualmente.",
                ))
                .child(
                    primary_button("empty-manual", "Escolher executável")
                        .mt_2()
                        .on_click(cx.listener(|this, _, _, cx| this.pick_manually(cx))),
                )
                .into_any_element();
        }
        let selected = self.config.selected.clone();
        let cards = self.found.iter().enumerate().map(|(index, launcher)| {
            let item = launcher.clone();
            selectable_card(
                ("launcher", index),
                launcher.kind.label(),
                launcher.target.describe(),
                selected.as_ref() == Some(launcher),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.status = format!("{} selecionado.", item.kind.label()).into();
                this.select(item.clone());
                cx.notify();
            }))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(cards)
            .into_any_element()
    }

    fn side_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = match &self.config.selected {
            Some(launcher) => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(launcher.kind.label()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(color(theme::TEXT_MUTED))
                        .child(launcher.target.describe()),
                ),
            None => div()
                .text_sm()
                .text_color(color(theme::TEXT_MUTED))
                .child("Nenhum launcher escolhido ainda."),
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_4()
            .w(theme::SIDE_PANEL_WIDTH)
            .child(
                panel()
                    .child(section_label("Launcher atual"))
                    .child(current),
            )
            .child(
                panel()
                    .child(section_label("Não achou o seu?"))
                    .child(
                        secondary_button("rescan", "Procurar de novo").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.rescan();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        secondary_button("manual", "Escolher manualmente")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_manually(cx))),
                    ),
            )
    }
}

impl Render for LauncherApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.config.selected.is_some();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BG))
            .font_family(theme::FONT_FAMILY)
            .text_color(color(theme::TEXT))
            .child(
                top_bar().child(brand("PaulinSMP")).child(
                    div()
                        .flex()
                        .gap_2()
                        .child(nav_tab("tab-play", "Jogar", true))
                        .child(nav_tab("tab-mods", "Mods", false))
                        .child(nav_tab("tab-settings", "Configurações", false)),
                ),
            )
            .child(
                sub_tab_bar()
                    .child(sub_tab("sub-launchers", "Launchers", true))
                    .child(sub_tab("sub-server", "Servidor", false)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .gap_6()
                    .p_6()
                    .min_h_0()
                    .child(
                        div()
                            .id("launcher-list")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_4()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .child("Escolha seu launcher"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(color(theme::TEXT_MUTED))
                                            .child("O Jogar atualiza os mods, prepara o perfil e abre o launcher."),
                                    ),
                            )
                            .child(self.launcher_cards(cx)),
                    )
                    .child(self.side_panel(cx)),
            )
            .child(
                div()
                    .h(px(3.0))
                    .w_full()
                    .flex_none()
                    .bg(color(theme::BAR))
                    .when_some(self.progress, |bar, fraction| {
                        bar.child(
                            div()
                                .h_full()
                                .w(relative(fraction.clamp(0.0, 1.0)))
                                .bg(color(theme::ACCENT)),
                        )
                    }),
            )
            .child(
                bottom_bar()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .px_3()
                            .py_2()
                            .rounded(theme::RADIUS)
                            .bg(color(theme::SURFACE))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme::TEXT_MUTED))
                                    .child("PaulinSMP Launcher"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child(if ready {
                                        "Pronto para jogar"
                                    } else {
                                        "Escolha um launcher"
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(color(theme::TEXT_MUTED))
                                    .truncate()
                                    .child(self.status.clone()),
                            ),
                    )
                    .child(
                        play_button("play", if self.busy { "Aguarde" } else { "Jogar" })
                            .when(self.busy, |button| button.opacity(0.6).cursor_default())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.play(cx);
                                cx.notify();
                            })),
                    ),
            )
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    application().run(|cx: &mut App| {
        theme::load_fonts(cx);
        if cx.compositor_name() == "headless" {
            log::error!(
                "sem servidor de janelas: o GPUI está em modo headless e nada vai aparecer"
            );
        }
        let bounds = Bounds::centered(None, size(px(980.0), px(640.0)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.0), px(520.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("PaulinSMP Launcher".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|_| LauncherApp::new()),
        );
        cx.spawn(async move |_| {
            if let Err(error) = window.await {
                log::error!("falha ao abrir a janela: {error:#}");
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
