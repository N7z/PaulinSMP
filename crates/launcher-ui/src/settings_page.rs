use gpui::{Context, div, prelude::*, px};
use launcher_core::{game_dir_for, packwiz};

use crate::LauncherApp;
use crate::components::{
    option_button, panel, secondary_button, section_label, setting_row, toggle,
};
use crate::theme::{self, color};

const MEMORY_OPTIONS: [(Option<u32>, &str); 5] = [
    (None, "Padrão"),
    (Some(2048), "2 GB"),
    (Some(4096), "4 GB"),
    (Some(6144), "6 GB"),
    (Some(8192), "8 GB"),
];

impl LauncherApp {
    pub fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let memory_buttons = MEMORY_OPTIONS
            .iter()
            .enumerate()
            .map(|(index, &(value, label))| {
                option_button(("memory", index), label, self.config.memory_mb == value).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.config.memory_mb = value;
                        this.save();
                        cx.notify();
                    }),
                )
            });

        let game_dir = self.config.selected.as_ref().map(game_dir_for);
        let game_dir_text = game_dir
            .as_ref()
            .map(|dir| dir.display().to_string())
            .unwrap_or_else(|| "—".to_string());

        let folder_controls = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_end()
            .gap_3()
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .text_color(color(theme::TEXT_MUTED))
                    .truncate()
                    .child(game_dir_text),
            )
            .when_some(game_dir.clone(), |row, dir| {
                row.child(
                    secondary_button("open-folder", "Abrir").on_click(cx.listener(
                        move |_, _, _, cx| {
                            let _ = std::fs::create_dir_all(&dir);
                            cx.open_with_system(&dir);
                        },
                    )),
                )
            });

        div()
            .id("settings")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .p_6()
            .overflow_y_scroll()
            .child(
                panel()
                    .child(section_label("Jogo"))
                    .child(
                        setting_row("Memória").child(div().flex().gap_2().children(memory_buttons)),
                    )
                    .child(setting_row("Pasta do jogo").child(folder_controls)),
            )
            .child(
                panel()
                    .child(section_label("Launcher"))
                    .child(setting_row("Fechar ao jogar").child(
                        toggle("close-on-play", self.config.close_on_play).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.config.close_on_play = !this.config.close_on_play;
                                this.save();
                                cx.notify();
                            },
                        )),
                    ))
                    .child(
                        setting_row("Verificar mods").child(
                            secondary_button("verify-mods", "Verificar no próximo Jogar")
                                .when(game_dir.is_none(), |button| button.opacity(0.5))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let Some(dir) = this.config.selected.as_ref().map(game_dir_for)
                                    else {
                                        return;
                                    };
                                    this.status = match packwiz::forget_checks(&dir) {
                                        Ok(()) => {
                                            "Os mods vão ser conferidos de novo no próximo Jogar."
                                                .into()
                                        }
                                        Err(error) => format!("Erro: {error:#}").into(),
                                    };
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(div().h(px(1.0)))
    }
}
