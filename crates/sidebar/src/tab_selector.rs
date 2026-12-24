use agent_settings::{AgentSettings, THREADS_LIST_MAX_WIDTH, THREADS_LIST_MIN_WIDTH};
use agent_ui::{Agent, AgentPanel, AgentThreadSource};
use editor::Editor;
use gpui::{
    Action as _, Anchor, AnyElement, App, Context, Entity, FocusHandle, Focusable, Pixels, Render,
    TaskExt, Window, prelude::*, px,
};
use project::AgentId;
use serde::{Deserialize, Serialize};
use settings::{Settings as _, SettingsStore};
use ui::{
    ContextMenu, ContextMenuEntry, Icon, IconButtonShape, IconName, IconSize, Label, PopoverMenu,
    PopoverMenuHandle, Tooltip, prelude::*, utils::platform_title_bar_height,
};
use workspace::item::TabContentParams;
use workspace::{
    DraggedTab, Event as WorkspaceEvent, MultiWorkspace, MultiWorkspaceEvent, Pane,
    Sidebar as WorkspaceSidebar, SidebarEvent, SidebarSide,
};

#[derive(Default, Serialize, Deserialize)]
struct SerializedTabSelector {
    width: Option<f32>,
    collapsed: bool,
}

pub struct TabSelector {
    multi_workspace: Entity<MultiWorkspace>,
    width: Pixels,
    width_set_by_user: bool,
    collapsed: bool,
    focus_handle: FocusHandle,
    search_editor: Entity<Editor>,
    new_menu_handle: PopoverMenuHandle<ContextMenu>,
    _multi_workspace_subscription: gpui::Subscription,
    workspace_subscriptions: Vec<gpui::Subscription>,
}

impl TabSelector {
    pub fn new(
        multi_workspace: Entity<MultiWorkspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let search_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Search tabs", window, cx);
            editor
        });
        cx.subscribe(&search_editor, |_, _, event, cx| {
            if matches!(event, editor::EditorEvent::BufferEdited) {
                cx.notify();
            }
        })
        .detach();

        let workspace_subscriptions = Self::subscribe_to_workspace(&multi_workspace, cx);
        let multi_workspace_subscription = cx.subscribe(
            &multi_workspace,
            |this, _, event: &MultiWorkspaceEvent, cx| {
                if matches!(event, MultiWorkspaceEvent::ActiveWorkspaceChanged { .. }) {
                    this.workspace_subscriptions =
                        Self::subscribe_to_workspace(&this.multi_workspace, cx);
                    cx.notify();
                }
            },
        );

        let mut previous_default_width =
            AgentSettings::get_global(cx).threads_sidebar.default_width;
        cx.observe_global::<SettingsStore>(move |this, cx| {
            let width = AgentSettings::get_global(cx).threads_sidebar.default_width;
            if previous_default_width != width {
                previous_default_width = width;
                if !this.width_set_by_user {
                    this.width = width.clamp(THREADS_LIST_MIN_WIDTH, THREADS_LIST_MAX_WIDTH);
                }
                cx.notify();
            }
        })
        .detach();

        Self {
            multi_workspace,
            width: previous_default_width.clamp(THREADS_LIST_MIN_WIDTH, THREADS_LIST_MAX_WIDTH),
            width_set_by_user: false,
            collapsed: false,
            focus_handle,
            search_editor,
            new_menu_handle: PopoverMenuHandle::default(),
            _multi_workspace_subscription: multi_workspace_subscription,
            workspace_subscriptions,
        }
    }

    fn subscribe_to_workspace(
        multi_workspace: &Entity<MultiWorkspace>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Subscription> {
        let workspace = multi_workspace.read(cx).workspace().clone();
        let panes = workspace.read(cx).panes().to_vec();
        let mut subscriptions = Vec::new();
        for pane in &panes {
            subscriptions.push(cx.observe(pane, |_, _, cx| cx.notify()));
        }
        subscriptions.push(
            cx.subscribe(&workspace, |this, _, event: &WorkspaceEvent, cx| {
                if let WorkspaceEvent::PaneAdded(pane) = event {
                    this.workspace_subscriptions
                        .push(cx.observe(pane, |_, _, cx| cx.notify()));
                }
                cx.notify();
            }),
        );
        subscriptions
    }

    fn toggle_collapsed(&mut self, cx: &mut Context<Self>) {
        self.collapsed = !self.collapsed;
        cx.emit(SidebarEvent::SerializeNeeded);
        cx.notify();
    }

    fn render_tab(
        &self,
        pane: Entity<Pane>,
        index: usize,
        item: Box<dyn workspace::ItemHandle>,
        is_active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item_id = item.item_id();
        let label = item.tab_content_text(0, cx);
        let is_terminal = item.downcast::<terminal_view::TerminalView>().is_some();
        let tab_content = if is_terminal {
            item.tab_content(
                TabContentParams {
                    detail: Some(0),
                    selected: is_active,
                    preview: false,
                    deemphasized: false,
                    max_title_len: None,
                    truncate_title_middle: false,
                },
                window,
                cx,
            )
        } else {
            h_flex()
                .min_w_0()
                .gap_1()
                .child(
                    item.tab_icon(window, cx)
                        .unwrap_or_else(|| Icon::new(IconName::FileTextOutlined))
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(Label::new(label.clone()).single_line())
                .into_any_element()
        };
        let indicator = workspace::pane::render_item_indicator(item.clone(), cx);
        let drag_data = DraggedTab {
            item: item.clone(),
            pane: pane.clone(),
            ix: index,
            detail: 0,
            is_active,
        };
        let click_pane = pane.clone();
        let drag_pane = pane.clone();
        let drop_pane = pane.clone();
        let close_pane = pane.clone();
        div()
            .id(("tab", item_id))
            .group("tab-row")
            .w_full()
            .px_2()
            .py_1()
            .rounded_sm()
            .when(is_active, |this| {
                this.bg(cx.theme().colors().element_selected)
            })
            .hover(|this| this.bg(cx.theme().colors().element_hover))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .child(div().min_w_0().flex_1().child(tab_content))
                    .when_some(indicator, |this, indicator| this.child(indicator))
                    .child(
                        IconButton::new(("close-tab", item_id), IconName::Close)
                            .shape(IconButtonShape::Square)
                            .size(ButtonSize::None)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .visible_on_hover("tab-row")
                            .tooltip(Tooltip::text("Close Tab"))
                            .on_click(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                close_pane.update(cx, |pane, cx| {
                                    pane.close_item_by_id(
                                        item_id,
                                        workspace::SaveIntent::Close,
                                        window,
                                        cx,
                                    )
                                    .detach_and_log_err(cx);
                                });
                            })),
                    ),
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                click_pane.update(cx, |pane, cx| {
                    pane.activate_item(index, true, true, window, cx);
                });
            }))
            .on_drag(drag_data, |tab, _, _, cx| cx.new(|_| tab.clone()))
            .drag_over::<DraggedTab>(move |tab, dragged_tab, _, cx| {
                if dragged_tab.pane != drag_pane || dragged_tab.ix != index {
                    tab.bg(cx.theme().colors().drop_target_background)
                } else {
                    tab
                }
            })
            .on_drop(cx.listener(move |_, dragged_tab: &DraggedTab, window, cx| {
                drop_pane.update(cx, |pane, cx| {
                    pane.drag_split_direction = None;
                    pane.handle_tab_drop(dragged_tab, index, false, window, cx);
                });
            }))
            .into_any_element()
    }

    fn render_pane(&self, pane: Entity<Pane>, label: String, cx: &mut Context<Self>) -> AnyElement {
        let click_pane = pane.clone();
        let drop_pane = pane.clone();
        let close_pane = pane;
        div()
            .id(("pane", drop_pane.entity_id()))
            .group("pane-row")
            .w_full()
            .px_2()
            .py_1()
            .mt_1()
            .rounded_sm()
            .text_color(cx.theme().colors().text_muted)
            .child(
                h_flex()
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Label::new(label).single_line()),
                    )
                    .child(
                        IconButton::new(("close-pane", drop_pane.entity_id()), IconName::Close)
                            .shape(IconButtonShape::Square)
                            .size(ButtonSize::None)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .visible_on_hover("pane-row")
                            .tooltip(Tooltip::text("Close Pane"))
                            .on_click(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                if close_pane.read(cx).items_len() == 0 {
                                    close_pane.update(cx, |_, cx| {
                                        cx.emit(workspace::pane::Event::Remove {
                                            focus_on_pane: None,
                                        });
                                    });
                                } else {
                                    close_pane.update(cx, |pane, cx| {
                                        pane.set_close_pane_if_empty(true, cx);
                                        pane.close_all_items(
                                            &workspace::pane::CloseAllItems {
                                                save_intent: Some(workspace::SaveIntent::Close),
                                                close_pinned: true,
                                            },
                                            window,
                                            cx,
                                        )
                                        .detach_and_log_err(cx);
                                    });
                                }
                            })),
                    ),
            )
            .hover(|this| this.bg(cx.theme().colors().element_hover))
            .on_click(cx.listener(move |_, _, window, cx| {
                window.focus(&click_pane.focus_handle(cx), cx);
            }))
            .drag_over::<DraggedTab>(|this, _, _, cx| {
                this.bg(cx.theme().colors().drop_target_background)
            })
            .on_drop(cx.listener(move |_, dragged_tab: &DraggedTab, window, cx| {
                let destination_index = drop_pane.read(cx).items_len();
                drop_pane.update(cx, |pane, cx| {
                    pane.drag_split_direction = None;
                    pane.handle_tab_drop(dragged_tab, destination_index, false, window, cx);
                });
            }))
            .into_any_element()
    }

    fn render_tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.multi_workspace.read(cx).workspace().clone();
        let query = self.search_editor.read(cx).text(cx).to_lowercase();
        let active_pane = workspace.read(cx).active_pane().clone();
        let panes = workspace.read(cx).panes().to_vec();
        let mut pane_rows = Vec::new();
        for (pane_index, pane) in panes.into_iter().enumerate() {
            let is_active_pane = pane.entity_id() == active_pane.entity_id();
            let (active_item_index, items) = {
                let pane = pane.read(cx);
                (
                    pane.active_item_index(),
                    pane.items().cloned().collect::<Vec<_>>(),
                )
            };
            let mut pane_contents = Vec::new();
            let mut has_matching_tab = false;
            for (index, item) in items.into_iter().enumerate() {
                if query.is_empty() || item.tab_content_text(0, cx).to_lowercase().contains(&query)
                {
                    has_matching_tab = true;
                    pane_contents.push(self.render_tab(
                        pane.clone(),
                        index,
                        item,
                        is_active_pane && active_item_index == index,
                        window,
                        cx,
                    ));
                }
            }
            if query.is_empty() || has_matching_tab {
                pane_rows.push(
                    v_flex()
                        .id(("pane-group", pane.entity_id()))
                        .child(self.render_pane(
                            pane.clone(),
                            format!("Pane {}", pane_index + 1),
                            cx,
                        ))
                        .children(pane_contents)
                        .into_any_element(),
                );
            }
        }
        v_flex()
            .id("vertical-tab-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(pane_rows)
    }

    fn render_collapsed_tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.multi_workspace.read(cx).workspace().clone();
        let query = self.search_editor.read(cx).text(cx).to_lowercase();
        let active_pane = workspace.read(cx).active_pane().clone();
        let panes = workspace.read(cx).panes().to_vec();
        let mut entries = Vec::new();

        for (pane_index, pane) in panes.into_iter().enumerate() {
            let pane_is_active = pane.entity_id() == active_pane.entity_id();
            let pane_id = pane.entity_id();
            let pane_handle = pane.clone();
            let pane_name = format!("Pane {}", pane_index + 1);
            let (active_item_index, items) = {
                let pane = pane.read(cx);
                (
                    pane.active_item_index(),
                    pane.items().cloned().collect::<Vec<_>>(),
                )
            };
            let mut tab_icons = Vec::new();
            let mut has_matching_tab = false;

            for (index, item) in items.into_iter().enumerate() {
                let title = item.tab_content_text(0, cx);
                if !query.is_empty() && !title.to_lowercase().contains(&query) {
                    continue;
                }
                has_matching_tab = true;

                let item_id = item.item_id();
                let is_terminal = item.downcast::<terminal_view::TerminalView>().is_some();
                let item_icon = if is_terminal {
                    item.tab_content(
                        TabContentParams {
                            detail: Some(0),
                            selected: pane_is_active && active_item_index == index,
                            preview: false,
                            deemphasized: false,
                            max_title_len: None,
                            truncate_title_middle: false,
                        },
                        window,
                        cx,
                    )
                } else {
                    item.tab_icon(window, cx)
                        .unwrap_or_else(|| Icon::new(IconName::FileTextOutlined))
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                };
                let drag_data = DraggedTab {
                    item: item.clone(),
                    pane: pane.clone(),
                    ix: index,
                    detail: 0,
                    is_active: pane_is_active && active_item_index == index,
                };
                let indicator = workspace::pane::render_item_indicator(item, cx);
                let tab_pane = pane.clone();
                let drag_pane = pane.clone();
                let drop_pane = pane.clone();
                tab_icons.push(
                    div()
                        .id(("collapsed-tab", item_id))
                        .relative()
                        .size_8()
                        .rounded_sm()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .when(pane_is_active && active_item_index == index, |this| {
                            this.bg(cx.theme().colors().element_selected)
                        })
                        .hover(|this| this.bg(cx.theme().colors().element_hover))
                        .child(item_icon)
                        .when_some(indicator, |this, indicator| {
                            this.child(div().absolute().top_1().right_1().child(indicator))
                        })
                        .tooltip(Tooltip::text(title))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            tab_pane.update(cx, |pane, cx| {
                                pane.activate_item(index, true, true, window, cx);
                            });
                        }))
                        .on_drag(drag_data, |tab, _, _, cx| cx.new(|_| tab.clone()))
                        .drag_over::<DraggedTab>(move |this, dragged_tab, _, cx| {
                            if dragged_tab.pane != drag_pane || dragged_tab.ix != index {
                                this.bg(cx.theme().colors().drop_target_background)
                            } else {
                                this
                            }
                        })
                        .on_drop(cx.listener(move |_, dragged_tab: &DraggedTab, window, cx| {
                            drop_pane.update(cx, |pane, cx| {
                                pane.drag_split_direction = None;
                                pane.handle_tab_drop(dragged_tab, index, false, window, cx);
                            });
                        }))
                        .into_any_element(),
                );
            }

            if query.is_empty() || has_matching_tab {
                let pane_drop_target = pane.clone();
                entries.push(
                    div()
                        .id(("collapsed-pane", pane_id))
                        .flex_none()
                        .child(
                            div()
                                .id(("collapsed-pane-button", pane_id))
                                .size_8()
                                .rounded_sm()
                                .items_center()
                                .justify_center()
                                .hover(|this| this.bg(cx.theme().colors().element_hover))
                                .child(
                                    Icon::new(IconName::Split)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                                .tooltip(Tooltip::text(pane_name))
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    window.focus(&pane_handle.focus_handle(cx), cx);
                                }))
                                .drag_over::<DraggedTab>(|this, _, _, cx| {
                                    this.bg(cx.theme().colors().drop_target_background)
                                })
                                .on_drop(cx.listener(
                                    move |_, dragged_tab: &DraggedTab, window, cx| {
                                        let destination_index =
                                            pane_drop_target.read(cx).items_len();
                                        pane_drop_target.update(cx, |pane, cx| {
                                            pane.drag_split_direction = None;
                                            pane.handle_tab_drop(
                                                dragged_tab,
                                                destination_index,
                                                false,
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )),
                        )
                        .children(tab_icons)
                        .into_any_element(),
                );
            }
        }

        v_flex()
            .id("collapsed-tab-list")
            .flex_1()
            .min_h_0()
            .items_center()
            .overflow_y_scroll()
            .children(entries)
    }

    fn render_sidebar_header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let not_fullscreen = !window.is_fullscreen() && !window.is_simple_fullscreen();
        let sidebar_on_left = self.side(cx) == SidebarSide::Left;
        let sidebar_on_right = self.side(cx) == SidebarSide::Right;
        let traffic_lights = cfg!(target_os = "macos") && not_fullscreen && sidebar_on_left;
        let left_window_controls = !cfg!(target_os = "macos") && not_fullscreen && sidebar_on_left;
        let right_window_controls =
            !cfg!(target_os = "macos") && not_fullscreen && sidebar_on_right;
        let header_height = platform_title_bar_height(window);

        h_flex()
            .h(header_height)
            .map(|this| {
                if traffic_lights {
                    this.pl(px(ui::utils::TRAFFIC_LIGHT_PADDING))
                } else if !left_window_controls {
                    this.pl_1p5()
                } else {
                    this
                }
            })
            .when(!right_window_controls, |this| this.pr_1p5())
            .gap_1()
            .child(Label::new("Tabs"))
    }

    fn render_sidebar_toggle_button(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = AgentSettings::get_global(_cx).sidebar_side() == SidebarSide::Right;

        let icon = if on_right {
            IconName::ThreadsSidebarRightOpen
        } else {
            IconName::ThreadsSidebarLeftOpen
        };
        IconButton::new("sidebar-close-toggle", icon)
            .icon_size(IconSize::Small)
            .on_click(|_, window, cx| {
                if let Some(multi_workspace) = window.root::<MultiWorkspace>().flatten() {
                    multi_workspace.update(cx, |multi_workspace, cx| {
                        multi_workspace.close_sidebar(window, cx);
                    });
                }
            })
    }

    fn render_toggle_collapse_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = self.side(cx) == SidebarSide::Right;
        let icon = if on_right && self.collapsed {
            IconName::ChevronLeft
        } else if on_right && !self.collapsed {
            IconName::ChevronRight
        } else if !on_right && self.collapsed {
            IconName::ChevronRight
        } else {
            IconName::ChevronLeft
        };
        let tooltip = if self.collapsed {
            "Expand tab selector"
        } else {
            "Collapse tab selector"
        };

        IconButton::new("collapse-tab-selector", icon)
            .icon_size(IconSize::Small)
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_collapsed(cx)))
    }

    fn render_new_menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ContextMenu>> {
        let workspace = self.multi_workspace.read(cx).workspace().clone();
        let weak_workspace = workspace.downgrade();

        // ACP agents are the external agents enabled in settings; terminal
        // CLI agents (bare `claude` / `codex` shells) are not listed here.
        let agent_server_store = workspace
            .read(cx)
            .project()
            .read(cx)
            .agent_server_store()
            .clone();
        let registry_store = project::AgentRegistryStore::try_global(cx);
        let registry_store_ref = registry_store.as_ref().map(|store| store.read(cx));
        let agent_server_store_ref = agent_server_store.read(cx);
        let mut external_agents: Vec<(AgentId, SharedString, Option<SharedString>)> =
            agent_server_store_ref
                .external_agents()
                .map(|agent_id| {
                    let display_name = agent_server_store_ref
                        .agent_display_name(agent_id)
                        .or_else(|| {
                            registry_store_ref
                                .as_ref()
                                .and_then(|store| store.agent(agent_id))
                                .map(|agent| agent.name().clone())
                        })
                        .unwrap_or_else(|| agent_id.0.clone());
                    let icon_path = agent_server_store_ref.agent_icon(agent_id).or_else(|| {
                        registry_store_ref
                            .as_ref()
                            .and_then(|store| store.agent(agent_id))
                            .and_then(|agent| agent.icon_path().cloned())
                    });
                    (agent_id.clone(), display_name, icon_path)
                })
                .collect();
        external_agents.sort_by_key(|(_, display_name, _)| display_name.to_lowercase());

        Some(ContextMenu::build(window, cx, |mut menu, _window, _cx| {
            menu = menu
                .item(
                    ContextMenuEntry::new("Terminal")
                        .icon(IconName::Terminal)
                        .icon_color(Color::Muted)
                        .handler(|window, cx| {
                            window.dispatch_action(
                                workspace::NewCenterTerminal::default().boxed_clone(),
                                cx,
                            )
                        }),
                )
                .item(
                    ContextMenuEntry::new("Blank Editor")
                        .icon(IconName::FileTextOutlined)
                        .icon_color(Color::Muted)
                        .handler(|window, cx| {
                            window.dispatch_action(workspace::NewFile.boxed_clone(), cx)
                        }),
                )
                .item(
                    ContextMenuEntry::new("Browser View")
                        .icon(IconName::ToolWeb)
                        .icon_color(Color::Muted)
                        .handler(|window, cx| {
                            window.dispatch_action(browser_view::OpenBrowser.boxed_clone(), cx)
                        }),
                )
                .separator()
                .header("Agents")
                .item(
                    ContextMenuEntry::new("Zed Agent")
                        .icon(IconName::ZedAgent)
                        .icon_color(Color::Muted)
                        .handler({
                            let weak_workspace = weak_workspace.clone();
                            move |window, cx| {
                                if let Some(workspace) = weak_workspace.upgrade() {
                                    // Only read the workspace here: updating it
                                    // again inside `open_new_agent_thread_item`
                                    // would panic on a re-entrant update.
                                    let panel = workspace.read(cx).panel::<AgentPanel>(cx);
                                    if panel.is_none() {
                                        log::warn!("tab selector: no AgentPanel in workspace, cannot open new agent item");
                                    }
                                    if let Some(panel) = panel {
                                        panel.update(cx, |panel, cx| {
                                            panel.open_new_agent_thread_item(
                                                Agent::NativeAgent,
                                                AgentThreadSource::Sidebar,
                                                window,
                                                cx,
                                            );
                                        });
                                    }
                                }
                            }
                        }),
                );
            for (agent_id, display_name, icon_path) in external_agents {
                let mut entry = ContextMenuEntry::new(display_name).icon_color(Color::Muted);
                if let Some(icon_path) = icon_path {
                    entry = entry.custom_icon_svg(icon_path);
                } else {
                    entry = entry.icon(IconName::Sparkle);
                }
                menu = menu.item(entry.handler({
                    let weak_workspace = weak_workspace.clone();
                    move |window, cx| {
                        if let Some(workspace) = weak_workspace.upgrade() {
                            // Only read the workspace here: updating it
                            // again inside `open_new_agent_thread_item`
                            // would panic on a re-entrant update.
                            let panel = workspace.read(cx).panel::<AgentPanel>(cx);
                            if panel.is_none() {
                                log::warn!("tab selector: no AgentPanel in workspace, cannot open new agent item");
                            }
                            if let Some(panel) = panel {
                                panel.update(cx, |panel, cx| {
                                    panel.open_new_agent_thread_item(
                                        Agent::from(agent_id.clone()),
                                        AgentThreadSource::Sidebar,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        }
                    }
                }));
            }
            menu
        }))
    }

    fn render_new_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = self.side(cx) == SidebarSide::Right;
        let weak_self = cx.weak_entity();
        PopoverMenu::new("tab-selector-new")
            .trigger_with_tooltip(
                IconButton::new("tab-selector-new", IconName::Plus).icon_size(IconSize::Small),
                |window, cx| Tooltip::text("New...")(window, cx),
            )
            .anchor(if on_right {
                Anchor::BottomLeft
            } else {
                Anchor::BottomRight
            })
            .with_handle(self.new_menu_handle.clone())
            .menu(move |window, cx| {
                weak_self
                    .update(cx, |this, cx| this.render_new_menu(window, cx))
                    .ok()
                    .flatten()
            })
    }

    fn render_sidebar_bottom_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let on_right = self.side(cx) == SidebarSide::Right;

        h_flex()
            .p_1()
            .gap_1()
            .when(on_right, |this| this.flex_row_reverse())
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .child(self.render_sidebar_toggle_button(cx))
            .child(div().flex_1())
            .child(self.render_new_button(cx))
            .child(self.render_toggle_collapse_button(cx))
    }
}

impl WorkspaceSidebar for TabSelector {
    fn width(&self, _cx: &App) -> Pixels {
        if self.collapsed { px(48.) } else { self.width }
    }

    fn set_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if let Some(width) = width {
            self.width = width.clamp(THREADS_LIST_MIN_WIDTH, THREADS_LIST_MAX_WIDTH);
            self.width_set_by_user = true;
        } else {
            self.width = AgentSettings::get_global(cx)
                .threads_sidebar
                .default_width
                .clamp(THREADS_LIST_MIN_WIDTH, THREADS_LIST_MAX_WIDTH);
            self.width_set_by_user = false;
        }
        cx.notify();
    }

    fn has_notifications(&self, _cx: &App) -> bool {
        false
    }

    fn side(&self, cx: &App) -> SidebarSide {
        AgentSettings::get_global(cx).sidebar_side()
    }

    fn prepare_for_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.collapsed {
            window.focus(&self.search_editor.focus_handle(cx), cx);
        }
    }

    fn serialized_state(&self, _cx: &App) -> Option<String> {
        serde_json::to_string(&SerializedTabSelector {
            width: self.width_set_by_user.then(|| f32::from(self.width)),
            collapsed: self.collapsed,
        })
        .ok()
    }

    fn restore_serialized_state(
        &mut self,
        state: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(serialized) = serde_json::from_str::<SerializedTabSelector>(state) {
            if let Some(width) = serialized.width {
                self.width = px(width).clamp(THREADS_LIST_MIN_WIDTH, THREADS_LIST_MAX_WIDTH);
                self.width_set_by_user = true;
            }
            self.collapsed = serialized.collapsed;
            cx.notify();
        }
    }
}

impl gpui::EventEmitter<SidebarEvent> for TabSelector {}

impl Focusable for TabSelector {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TabSelector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_font = theme_settings::setup_ui_font(window, cx);

        let color = cx.theme().colors();
        let bg = color.background.blend(color.panel_background);

        // if self.collapsed {
        //     return v_flex()
        //         .id("vertical-tab-selector-collapsed")
        //         .w_full()
        //         .pt_2()
        //         .items_center()
        //         .track_focus(&self.focus_handle)
        //         .child(
        //             IconButton::new("expand-tab-selector", IconName::ChevronRight)
        //                 .icon_size(IconSize::Small)
        //                 .tooltip(Tooltip::text("Open tab selector"))
        //                 .on_click(cx.listener(|this, _, _, cx| this.toggle_collapsed(cx))),
        //         )
        //         .child(self.render_collapsed_tabs(window, cx))
        //         .child(self.render_sidebar_bottom_bar(cx));
        // }

        v_flex()
            .id("vertical-tab-selector")
            .size_full()
            .track_focus(&self.focus_handle)
            .font(ui_font)
            .bg(bg)
            .when(self.side(cx) == SidebarSide::Left, |el| el.border_r_1())
            .when(self.side(cx) == SidebarSide::Right, |el| el.border_l_1())
            .border_color(color.border)
            .child(self.render_sidebar_header(window, cx))
            .child(
                h_flex()
                    .mx_2()
                    .my_2()
                    .px_2()
                    .h_8()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().colors().border)
                    .child(Icon::new(IconName::MagnifyingGlass).size(IconSize::Small))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .pl_2()
                            .child(self.search_editor.clone()),
                    ),
            )
            .when(!self.collapsed, |this| {
                this.child(self.render_tabs(window, cx))
            })
            .when(self.collapsed, |this| {
                this.child(self.render_collapsed_tabs(window, cx))
            })
            .child(self.render_sidebar_bottom_bar(cx))
    }
}
