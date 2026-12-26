//! Isolated headless GPUI integration tests for `FerKitWorkspace`.

use crate::config::WorkspaceConfig;
use crate::theme::PIPELINE_TARGET_ID;
use crate::views::ToolViewLayout;
use crate::workspace::FerKitWorkspace;
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn headless_workspace_isolated_verifies_tools_favorites_tabs_theme_and_pipeline(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);

    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // Verify initial state (4 default favorites, 3 default tabs, dark mode enabled)
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.registry.list().len(), ferkit_core::FULL_TOOL_COUNT);
        assert_eq!(ws.favorite_tools.len(), 4);
        assert_eq!(ws.active_tool_id, "json-format");
        assert!(ws.dark_mode);
        assert_eq!(ws.tabs.len(), 3);
        assert!(ws.last_error.is_none());
        assert!(ws.output_editor.read(cx).text().len() > 0);
    });

    // A cached sidebar must invalidate when a tool is pinned, even if the layout is unchanged.
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("sidebar-fav-tool-binary-codec").is_none());
    cx.update(|_, cx| {
        workspace.update(cx, |ws, cx| {
            ws.toggle_favorite_tool("binary-codec", cx);
            assert_eq!(ws.favorite_tools.len(), 5);
        });
    });
    cx.run_until_parked();
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("sidebar-fav-tool-binary-codec").is_some());

    // Switch tools, toggle theme, open new tab, test arbitrary pipeline tool addition + intermediate step inspection
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("x509-decode", false, window, cx);
            assert_eq!(ws.active_tool_id, "x509-decode");

            ws.select_tool("jwt-sign", false, window, cx);
            assert_eq!(ws.active_tool_id, "jwt-sign");
            // jwt-sign has 12 algorithms -> should use searchable Select dropdown
            assert!(ws.select_option_states.contains_key("algorithm"));
            // expires_in_secs is Int -> should use editable NumberInput
            assert!(ws.int_option_inputs.contains_key("expires_in_secs"));
            // secret is secret Text -> should exist in text_option_inputs
            assert!(ws.text_option_inputs.contains_key("secret"));

            ws.toggle_theme(window, cx);
            assert!(!ws.dark_mode);

            ws.open_new_tab(window, cx);
            assert_eq!(ws.tabs.len(), 4);

            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            // Add an arbitrary non-quick-step tool (slugify) to pipeline
            ws.pipeline_add_step("slugify", window, cx);
            ws.set_pipeline_step_arg(2, "indent=4 sort_keys=true".to_owned(), window, cx);
            assert_eq!(ws.pipeline_steps.len(), 4);
            let cli = ws.pipeline_cli_command().unwrap();
            assert!(cli.contains("ferkit pipe"));
            assert!(cli.contains("indent=4"));
            assert!(cli.contains("slugify"));
        });
        let _ = window.draw(cx);
    });
    cx.run_until_parked();

    // Inspect intermediate step #1 output
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.pipeline_select_step(Some(1), window, cx);
            assert_eq!(ws.pipeline_selected_step(), Some(1));
            ws.pipeline_select_step(None, window, cx);
            assert_eq!(ws.pipeline_selected_step(), None);
        });
        let _ = window.draw(cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn headless_workspace_isolates_per_tab_options_and_respects_auto_run_false(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);

    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    let (tab1_id, tab2_id) = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            let t1 = ws.active_tab_id;
            ws.set_int_option("indent", 4, window, cx);
            ws.open_new_tab(window, cx);
            let t2 = ws.active_tab_id;
            assert_ne!(t1, t2);
            // Tab 2 starts with default indent=2, independent of Tab 1's indent=4
            let t2_indent = ws
                .option_values
                .get("json-format")
                .map(|o| o.get_i64("indent", -1));
            assert_eq!(t2_indent, Some(2));

            // Disable auto_run and switch back to tab 1
            ws.set_auto_run(false, window, cx);
            ws.activate_tab(t1, window, cx);
            let t1_indent = ws
                .option_values
                .get("json-format")
                .map(|o| o.get_i64("indent", -1));
            assert_eq!(t1_indent, Some(4));
            assert!(
                !ws.is_running,
                "auto_run=false must not auto-execute on tab switch"
            );

            // Switching tools with auto_run=false must not auto-execute either
            ws.select_tool("hash", false, window, cx);
            assert!(!ws.is_running);
            assert_eq!(ws.output_editor.read(cx).text().len(), 0);

            // Manual Run must execute cleanly
            ws.trigger_execute_immediate(window, cx);
            (t1, t2)
        })
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert!(ws.last_error.is_none());
            assert!(ws.output_editor.read(cx).text().len() > 0);

            // Verify diff layout clear_input clears BOTH left and right buffers
            ws.select_tool("text-diff", false, window, cx);
            ws.clear_input(window, cx);
            assert_eq!(ws.primary_input.read(cx).text().len(), 0);
            assert_eq!(ws.secondary_input.read(cx).text().len(), 0);
            assert_eq!(ws.output_editor.read(cx).text().len(), 0);

            // Cleanly close tab 2
            ws.close_tab(tab2_id, window, cx);
            assert_eq!(ws.active_tab_id, tab1_id);
        });
        let _ = window.draw(cx);
    });
}

#[gpui_kit::test]
fn headless_workspace_all_tools_run_cleanly_on_default_samples(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    let all_ids: Vec<&'static str> = cx.update(|_, cx| {
        workspace
            .read(cx)
            .registry
            .list()
            .iter()
            .map(|t| t.id())
            .collect()
    });
    assert_eq!(all_ids.len(), ferkit_core::FULL_TOOL_COUNT);

    for tool_id in all_ids {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool(tool_id, false, window, cx);
            });
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            assert!(
                ws.last_error.is_none(),
                "tool `{tool_id}` failed on default sample: {:?}",
                ws.last_error
            );
            assert!(
                ws.output_editor.read(cx).text().len() > 0,
                "tool `{tool_id}` produced empty output on default sample"
            );
            let _ = window.draw(cx);
        });
    }
}

#[gpui_kit::test]
fn headless_workspace_two_pane_compare_and_swap_flip(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        // Regression test: desktop keybindings (`secondary-*` via KeyBinding::load) must never panic
        crate::app::bind_ferkit_keys(cx);
    });

    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // Verify startup focuses the workspace so Cmd+K / shortcuts work immediately without clicking
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        assert!(
            ws.focus_handle.is_focused(window),
            "workspace root should be focused immediately on startup"
        );
    });

    // Verify TwoPaneCompare layout on json-diff, list-compare, json-schema-validate
    for tool_id in ["json-diff", "list-compare", "json-schema-validate"] {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool(tool_id, false, window, cx);
                assert_eq!(ws.active_layout(), ToolViewLayout::TwoPaneCompare);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            assert!(ws.last_error.is_none(), "{tool_id}: {:?}", ws.last_error);
            assert!(ws.output_editor.read(cx).text().len() > 0);
            let _ = window.draw(cx);
        });
    }

    // Verify Swap & Flip across paired tools (base64-encode -> base64-decode)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("base64-encode", false, window, cx);
        });
    });
    cx.run_until_parked();

    let original_input = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            let orig = ws.primary_input.read(cx).text().to_string();
            ws.swap_io(window, cx);
            assert_eq!(ws.active_tool_id, "base64-decode");
            orig
        })
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.last_error.is_none());
        assert_eq!(ws.output_editor.read(cx).text().to_string(), original_input);
    });

    // Verify Swap & Flip across single-tool directional option (base-codec encode -> decode)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("base-codec", false, window, cx);
        });
    });
    cx.run_until_parked();

    let base_orig = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            let orig = ws.primary_input.read(cx).text().to_string();
            ws.swap_io(window, cx);
            let mode = ws
                .option_values
                .get("base-codec")
                .map(|o| o.get_str("mode", "").to_owned());
            assert_eq!(mode.as_deref(), Some("decode"));
            orig
        })
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.last_error.is_none());
        assert_eq!(ws.output_editor.read(cx).text().to_string(), base_orig);
    });

    // Verify Swap & Flip on qr-generate (default unicode render!) -> qr-decode
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("qr-generate", false, window, cx);
        });
    });
    cx.run_until_parked();

    let qr_orig = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            let orig = ws.primary_input.read(cx).text().to_string();
            ws.swap_io(window, cx);
            assert_eq!(ws.active_tool_id, "qr-decode");
            orig
        })
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(
            ws.last_error.is_none(),
            "qr-generate -> qr-decode Swap & Flip failed: {:?}",
            ws.last_error
        );
        assert_eq!(
            ws.output_editor.read(cx).text().to_string().trim(),
            qr_orig.trim()
        );
    });

    // Verify Swap & Flip on punycode-qp MIME header mode (`mime-header-encode-b` -> `mime-header-decode`)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("punycode-qp", false, window, cx);
            ws.set_text_option("mode", "mime-header-encode-b".to_owned(), window, cx);
            ws.primary_input.update(cx, |ed, cx| {
                ed.set_value("你好 FerKit".to_owned(), window, cx);
            });
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.swap_io(window, cx);
            let mode = ws
                .option_values
                .get("punycode-qp")
                .map(|o| o.get_str("mode", "").to_owned());
            assert_eq!(mode.as_deref(), Some("mime-header-decode"));
        });
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(
            ws.last_error.is_none(),
            "punycode-qp flip error: {:?}",
            ws.last_error
        );
        assert_eq!(ws.output_editor.read(cx).text().to_string(), "你好 FerKit");
    });

    // Verify binary file attachment via load_file_path + qr-decode on a real PNG file
    let tmp_png =
        std::env::temp_dir().join(format!("ferkit-gpui-qr-test-{}.png", std::process::id()));
    let png_bytes = {
        use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};
        let reg = ToolRegistry::with_builtin_tools();
        let qr = reg.get("qr-generate").unwrap();
        let mut opts = ToolOptions::new();
        opts.insert(
            "render",
            ferkit_core::OptionValue::Text("png-data-uri".to_owned()),
        );
        let uri = qr
            .execute(
                &ToolInput::from_text("ferkit-binary-drop-ok"),
                &opts,
                &CancellationToken::new(),
            )
            .unwrap()
            .text;
        let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
        decode_b64_for_test(b64)
    };
    std::fs::write(&tmp_png, &png_bytes).unwrap();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("qr-decode", false, window, cx);
            ws.load_file_path(tmp_png.clone(), window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        assert!(
            ws.pending_binary_file.as_ref().map(|b| b.path.as_path()) == Some(tmp_png.as_path()),
            "expected binary file to be attached"
        );
        assert!(
            ws.pending_binary_file
                .as_ref()
                .is_some_and(|b| b.bytes_len == png_bytes.len()),
            "expected cached binary byte length to match file size"
        );
        assert!(
            ws.last_error.is_none(),
            "qr-decode binary error: {:?}",
            ws.last_error
        );
        assert_eq!(
            ws.output_editor.read(cx).text().to_string().trim(),
            "ferkit-binary-drop-ok"
        );
        let _ = window.draw(cx);
    });
    let _ = std::fs::remove_file(&tmp_png);
}

#[gpui_kit::test]
fn headless_workspace_multilingual_i18n_search_and_dense_toolbars(cx: &mut TestAppContext) {
    use crate::i18n::Locale;

    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // 1. Every one of the built-in tools must have localized titles, summaries, and option labels in all 5 locales
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.registry.list().len(), ferkit_core::FULL_TOOL_COUNT);
        let mut missing_opts = Vec::new();
        for tool in ws.registry.list() {
            for locale in Locale::ALL {
                let name = locale.tool_name(tool.id(), tool.name());
                assert!(
                    !name.is_empty(),
                    "empty localized tool name for {} in {:?}",
                    tool.id(),
                    locale
                );
                let summary = locale.tool_summary(tool.id(), tool.summary());
                assert!(
                    !summary.is_empty(),
                    "empty localized summary for {} in {:?}",
                    tool.id(),
                    locale
                );
                if locale != Locale::En {
                    assert_ne!(
                        summary,
                        tool.summary(),
                        "summary fell back to English for {} in {:?}",
                        tool.id(),
                        locale
                    );
                }
                for opt in tool.options_schema() {
                    let label = locale.option_label(opt.key, opt.label);
                    assert!(!label.is_empty());
                    if locale != Locale::En && label == opt.label {
                        missing_opts.push(format!("{:?}:{}:{}", locale, tool.id(), opt.key));
                    }
                }
            }
        }
        assert!(
            missing_opts.is_empty(),
            "option labels fell back to English: {:?}",
            missing_opts
        );

        // 2. Multilingual search finds tools by Chinese, Japanese, Korean, and English queries
        let zh_qr = ws.search_tools_multilingual("二维码");
        assert!(
            zh_qr.iter().any(|t| t.id() == "qr-generate")
                && zh_qr.iter().any(|t| t.id() == "qr-decode"),
            "Chinese query `二维码` must match qr-generate & qr-decode"
        );
        let zh_list = ws.search_tools_multilingual("列表");
        assert!(
            zh_list.iter().any(|t| t.id() == "list-convert"),
            "Chinese query `列表` must match list-convert"
        );
        let zh_ts = ws.search_tools_multilingual("时间戳");
        assert!(
            zh_ts.iter().any(|t| t.id() == "timestamp"),
            "Chinese query `时间戳` must match timestamp"
        );
        let ja_pw = ws.search_tools_multilingual("パスワード");
        assert!(ja_pw.iter().any(|t| t.id() == "password-gen"));
        let ko_pw = ws.search_tools_multilingual("비밀번호");
        assert!(ko_pw.iter().any(|t| t.id() == "password-gen"));
    });

    // 3. Switch across all 5 locales live and render dense multi-option toolbars without panic
    for locale in Locale::ALL {
        for tool_id in ["list-convert", "webhook-verify", "regex-test", "json-diff"] {
            cx.update(|window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.set_locale(locale, window, cx);
                    assert_eq!(ws.locale, locale);
                    ws.select_tool(tool_id, false, window, cx);
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
                let ws = workspace.read(cx);
                assert!(
                    ws.last_error.is_none(),
                    "{tool_id} failed in locale {locale:?}: {:?}",
                    ws.last_error
                );
            });
        }
    }

    // 4. Regression check: Editor panes must fill full vertical container height (NOT clip at ~2-3 lines)
    for tool_id in ["list-convert", "json-diff", "text-diff", PIPELINE_TARGET_ID] {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool(tool_id, false, window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            let in_bounds = ws
                .primary_input
                .read(cx)
                .prepaint_caret_geometry()
                .expect("primary editor must prepaint")
                .input_bounds();
            let min_expected = if matches!(tool_id, "json-diff" | "text-diff") {
                gpui_kit::px(140.0)
            } else {
                gpui_kit::px(280.0)
            };
            assert!(
                in_bounds.size.height >= min_expected,
                "primary_input on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                in_bounds.size.height,
                min_expected
            );
            if matches!(tool_id, "json-diff" | "text-diff") {
                let sec_bounds = ws
                    .secondary_input
                    .read(cx)
                    .prepaint_caret_geometry()
                    .expect("secondary editor must prepaint")
                    .input_bounds();
                assert!(
                    sec_bounds.size.height >= min_expected,
                    "secondary_input on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                    sec_bounds.size.height,
                    min_expected
                );
            }
            if tool_id != "text-diff" {
                let out_bounds = ws
                    .output_editor
                    .read(cx)
                    .prepaint_caret_geometry()
                    .expect("output editor must prepaint")
                    .input_bounds();
                assert!(
                    out_bounds.size.height >= min_expected,
                    "output_editor on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                    out_bounds.size.height,
                    min_expected
                );
            }
        });
    }
}

#[gpui_kit::test]
fn headless_workspace_native_ux_preview_recipes_recents_and_localized_choices(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::component::select::SelectItem as _;
    use gpui_kit::SharedString;

    use crate::app::{
        bind_ferkit_keys, set_native_menus, PaletteConfirm, PaletteNext, PalettePrev,
    };
    use crate::i18n::Locale;
    use crate::views::preview::VisualPreview;
    use crate::workspace::io::resolve_export_payload;
    use crate::workspace::options::OptionSelectChoice;

    cx.update(|cx| {
        gpui_kit::component::init(cx);
        bind_ferkit_keys(cx);
        for locale in Locale::ALL {
            set_native_menus(locale, cx);
        }
    });

    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // 1. Soft wrap toggle + Editor font zoom clamping (10..=24) & reset (13)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert!(!ws.soft_wrap);
            assert_eq!(ws.editor_font_size, 13);
            ws.toggle_soft_wrap(window, cx);
            assert!(ws.soft_wrap);
            ws.adjust_editor_font_size(20, cx);
            assert_eq!(ws.editor_font_size, 24);
            ws.adjust_editor_font_size(-30, cx);
            assert_eq!(ws.editor_font_size, 10);
            ws.reset_editor_font_size(cx);
            assert_eq!(ws.editor_font_size, 13);
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    // 2. Live visual previews: color-convert, qr-generate (png-data-uri & svg), barcode-gen, svg-placeholder
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("color-convert", false, window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        let ws = workspace.read(cx);
        assert!(
            matches!(ws.visual_preview, Some(VisualPreview::Color(_))),
            "color-convert must build a Color visual preview"
        );
        workspace.update(cx, |ws, cx| {
            ws.set_preview_mode_visual(false, cx);
            assert!(!ws.preview_mode_visual);
            ws.set_preview_mode_visual(true, cx);
            assert!(ws.preview_mode_visual);
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    // QR Code PNG Data URI -> live image preview + native binary PNG export decoding
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("qr-generate", false, window, cx);
            ws.set_select_option("render", "png-data-uri".to_owned(), window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        let ws = workspace.read(cx);
        assert!(
            matches!(
                ws.visual_preview,
                Some(VisualPreview::Image {
                    format_label: "PNG",
                    width_px,
                    height_px,
                    is_binary_exportable: true,
                    ..
                }) if width_px > 0 && height_px > 0
            ),
            "qr-generate png-data-uri must build exportable PNG preview with non-zero dimensions"
        );
        let out_text = ws.output_editor.read(cx).text().to_string();
        let (png_bytes, ext) = resolve_export_payload(&out_text, "txt", None);
        assert_eq!(ext, "png");
        assert!(
            png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "exported PNG bytes must have valid PNG magic header"
        );
        // Explicitly requesting `.txt` preserves raw Data URI text
        let (raw_bytes, _) =
            resolve_export_payload(&out_text, "txt", Some(std::path::Path::new("qr.txt")));
        assert!(raw_bytes.starts_with(b"data:image/png;base64,"));
    });

    // SVG tools: qr-generate svg, barcode-gen, svg-placeholder (svg & html-img)
    for (tool_id, opt_pair) in [
        ("qr-generate", Some(("render", "svg"))),
        ("barcode-gen", None),
        ("svg-placeholder", None),
        ("svg-placeholder", Some(("format", "html-img"))),
    ] {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool(tool_id, false, window, cx);
                if let Some((k, v)) = opt_pair {
                    ws.set_select_option(k, v.to_owned(), window, cx);
                }
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(
                    ws.visual_preview,
                    Some(VisualPreview::Image {
                        format_label: "SVG",
                        width_px,
                        height_px,
                        ..
                    }) if width_px > 0 && height_px > 0
                ),
                "{tool_id} ({opt_pair:?}) must produce an SVG visual preview with non-zero dimensions"
            );
        });
    }

    // Markdown / HTML rich document live previews (`markdown-html` html & toc, `html-to-markdown`)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("markdown-html", false, window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        let ws = workspace.read(cx);
        assert!(
            matches!(ws.visual_preview, Some(VisualPreview::Html(_))),
            "markdown-html (html mode) must produce a live HTML visual preview"
        );
        workspace.update(cx, |ws, cx| {
            ws.set_select_option("mode", "toc".to_owned(), window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        let ws = workspace.read(cx);
        assert!(
            matches!(ws.visual_preview, Some(VisualPreview::Markdown(_))),
            "markdown-html (toc mode) must produce a live Markdown visual preview"
        );
        workspace.update(cx, |ws, cx| {
            ws.select_tool("html-to-markdown", false, window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        let _ = window.draw(cx);
        let ws = workspace.read(cx);
        assert!(
            matches!(ws.visual_preview, Some(VisualPreview::Markdown(_))),
            "html-to-markdown must produce a live Markdown visual preview"
        );
    });

    // 3. Recently Used tools MRU tracking (skips pipeline, deduplicates, caps at 8)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.recent_tools.clear();
            for id in [
                "base64-encode",
                "url-encode",
                "hash",
                "totp",
                "jwt-decode",
                "sql-format",
                "xml-format",
                "keygen",
                "x509-decode",
                "url-encode",
                PIPELINE_TARGET_ID,
            ] {
                ws.select_tool(id, false, window, cx);
            }
            assert_eq!(ws.recent_tools.len(), 8);
            assert_eq!(ws.recent_tools[0], "url-encode");
            assert_eq!(ws.recent_tools[1], "x509-decode");
            assert!(!ws.recent_tools.contains(&PIPELINE_TARGET_ID));
        });
    });
    cx.run_until_parked();

    // 4. Saved Pipeline Recipes CRUD (save custom, auto-name, load, delete)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            assert_eq!(ws.saved_recipes.len(), 3);
            ws.pipeline_clear_steps(window, cx);
            ws.pipeline_add_step("url-decode", window, cx);
            ws.pipeline_add_step("base64-decode", window, cx);
            ws.pipeline_recipe_name_input.update(cx, |input, cx| {
                input.set_value("My Auth Decode", window, cx);
            });
            ws.pipeline_save_current_recipe(window, cx);
            assert_eq!(ws.saved_recipes.len(), 4);
            assert_eq!(ws.saved_recipes[0].name, "My Auth Decode");
            assert_eq!(
                ws.saved_recipes[0].steps,
                vec!["url-decode".to_owned(), "base64-decode".to_owned()]
            );
            assert!(ws.pipeline_recipe_name_input.read(cx).value().is_empty());

            // Load built-in recipe at index 2 ("Gzip → JSON")
            ws.pipeline_load_recipe(2, window, cx);
            assert_eq!(
                ws.pipeline_steps,
                vec!["gzip-decompress".to_owned(), "json-format".to_owned()]
            );

            // Delete custom recipe
            ws.pipeline_delete_recipe(0, cx);
            assert_eq!(ws.saved_recipes.len(), 3);
        });
        window.refresh();
        let _ = window.draw(cx);
    });
    cx.run_until_parked();

    // 5. Localized Option Choices, Descriptions & Real `ferkit-core` ToolError Localization
    for locale in [Locale::ZhCn, Locale::ZhTw, Locale::Ja, Locale::Ko] {
        for choice in ["sql-in", "rust-serde", "16", "unix", "strip-to-png"] {
            assert_ne!(
                locale.option_choice_label(choice),
                choice,
                "choice `{choice}` must be localized in {locale:?}"
            );
        }
        for opt_key in ["pattern", "sort_keys", "indent", "wifi_ssid", "root_name"] {
            assert_ne!(
                locale.option_description(opt_key, "fallback"),
                "fallback",
                "option description `{opt_key}` must be localized in {locale:?}"
            );
        }
    }
    let zh_choice_lbl = Locale::ZhCn.option_choice_label("sql-in");
    assert!(zh_choice_lbl.contains("SQL IN") && zh_choice_lbl.contains("字符串"));
    let choice_item = OptionSelectChoice {
        raw_value: "sql-in",
        display_label: SharedString::from(zh_choice_lbl),
    };
    assert!(choice_item.matches("sql-in"));
    assert!(choice_item.matches("字符串"));

    // Verify actual lowercase `ToolError::Display` strings from `ferkit-core` localize cleanly
    let real_json_err =
        ferkit_core::ToolError::InvalidInput("invalid JSON: expected value at line 1".to_owned())
            .to_string();
    let loc_json_err = Locale::ZhCn.localize_error(&real_json_err);
    assert!(
        loc_json_err.contains("输入无效") && loc_json_err.contains("JSON 格式无效"),
        "got: {loc_json_err}"
    );
    assert!(loc_json_err.contains("expected value at line 1"));

    let real_pipe_err = ferkit_core::ToolError::PipelineStep {
        step: 2,
        tool: "json-format".to_owned(),
        source: Box::new(ferkit_core::ToolError::InvalidInput(
            "empty input payload".to_owned(),
        )),
    }
    .to_string();
    let loc_pipe_err = Locale::Ja.localize_error(&real_pipe_err);
    assert!(
        loc_pipe_err.contains("パイプライン手順 #2") && loc_pipe_err.contains("入力が空です"),
        "got: {loc_pipe_err}"
    );

    // Switching locale live rebuilds Select dropdown labels & binary placeholder, and tab cycling wraps
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("list-convert", false, window, cx);
            ws.set_locale(Locale::ZhCn, window, cx);
            let preset_select = ws
                .select_option_states
                .get("preset")
                .expect("list-convert preset Select state");
            let selected_val = preset_select.read(cx).selected_value().copied();
            assert_eq!(selected_val, Some("sql-in"));

            // Adjacent tab cycling (`Ctrl+Tab` / `Ctrl+Shift+Tab`) wraps cleanly across tabs
            ws.open_new_tab(window, cx);
            let count = ws.tabs.len();
            assert!(count >= 2);
            let before_id = ws.active_tab_id;
            ws.activate_adjacent_tab(1, window, cx);
            let after_next = ws.active_tab_id;
            assert_ne!(after_next, before_id);
            ws.activate_adjacent_tab(-1, window, cx);
            assert_eq!(ws.active_tab_id, before_id);
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    // 6. Command Palette keyboard navigation (Next/Prev/Confirm) + Locale menu toggle + 2MB async cancel stress
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.toggle_locale_menu(cx);
            assert!(ws.locale_menu_open);
            ws.close_command_palette(window, cx);
            assert!(!ws.locale_menu_open);

            ws.open_command_palette(window, cx);
            assert!(ws.palette_open);
            assert_eq!(ws.palette_selected, 0);
            ws.handle_palette_next(&PaletteNext, window, cx);
            assert_eq!(ws.palette_selected, 1);
            ws.handle_palette_prev(&PalettePrev, window, cx);
            assert_eq!(ws.palette_selected, 0);
            let expected_first_id = ws.palette_results[0].id();
            ws.handle_palette_confirm(&PaletteConfirm, window, cx);
            assert!(!ws.palette_open);
            assert_eq!(ws.active_tool_id, expected_first_id);
        });
        window.refresh();
        let _ = window.draw(cx);
    });
    cx.run_until_parked();

    // Rapid large-payload cancellation: first 2MB payload is superseded by a clean JSON object
    let huge_payload = format!("[{}]", vec!["\"ferkit\""; 200_000].join(","));
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("json-format", false, window, cx);
            ws.primary_input.update(cx, |ed, cx| {
                ed.set_value(huge_payload, window, cx);
            });
            ws.trigger_execute_immediate(window, cx);
            // Immediately supersede with small input so generation + cancellation guard fires
            ws.primary_input.update(cx, |ed, cx| {
                ed.set_value(r#"{"superseded":true}"#.to_owned(), window, cx);
            });
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.last_error.is_none());
        let out = ws.output_editor.read(cx).text().to_string();
        assert!(
            out.contains("\"superseded\": true"),
            "final output must reflect the latest superseded run, got: {out}"
        );
    });
}

#[gpui_kit::test]
fn headless_workspace_settings_modal_multitab_config_preservation_and_recipe_secret_redaction(
    cx: &mut gpui_kit::TestAppContext,
) {
    use ferkit_core::OptionValue;

    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // 1. Multi-tab config persistence: editing indent=4 in Tab 1, then switching to Tab 2
    //    (which starts isolated at indent=2), must NOT overwrite Tab 1's saved indent=4 in config!
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.set_int_option("indent", 4, window, cx);
            ws.open_new_tab(window, cx);
            let tab2_indent = ws
                .option_values
                .get("json-format")
                .map(|o| o.get_i64("indent", -1));
            assert_eq!(tab2_indent, Some(2));

            let snapshot = ws.build_config_snapshot();
            assert_eq!(
                snapshot
                    .tool_options
                    .get("json-format")
                    .and_then(|o| o.get("indent")),
                Some(&OptionValue::Int(4)),
                "switching to a fresh tab must not clobber previously saved tool options"
            );
        });
    });

    // 2. Settings modal open/render/toggles/hotkey preset/clear recents/reset saved options/close
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("jwt-decode", false, window, cx);
            assert!(!ws.recent_tools.is_empty());

            ws.open_settings(cx);
            assert!(ws.settings_open);

            ws.set_auto_detect_clipboard(false, cx);
            assert!(!ws.auto_detect_clipboard);

            ws.set_global_hotkey_preset(Some("Ctrl+Shift+Space".to_owned()), window, cx);
            assert_eq!(ws.active_hotkey_combo(), "Ctrl+Shift+Space");

            ws.set_global_hotkey_enabled(false, window, cx);
            assert!(!ws.global_hotkey_enabled);
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.clear_recent_tools(cx);
            assert!(ws.recent_tools.is_empty());

            ws.reset_saved_tool_options(window, cx);
            let snapshot = ws.build_config_snapshot();
            assert!(
                snapshot.tool_options.is_empty(),
                "resetting saved tool options should clear persisted overrides"
            );

            // Esc closes Settings modal
            ws.close_command_palette(window, cx);
            assert!(!ws.settings_open);
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    // 3. Pipeline recipe saving & config persistence must redact secret step options (`key`, `secret`)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            ws.pipeline_clear_steps(window, cx);
            ws.pipeline_add_step("webhook-verify", window, cx);
            ws.set_pipeline_step_arg(
                0,
                "provider=stripe secret=whsec_never_persist_me".to_owned(),
                window,
                cx,
            );
            ws.pipeline_recipe_name_input.update(cx, |input, cx| {
                input.set_value("Stripe Verify", window, cx);
            });
            ws.pipeline_save_current_recipe(window, cx);

            let saved = &ws.saved_recipes[0];
            assert_eq!(saved.name, "Stripe Verify");
            assert_eq!(saved.step_args[0], "provider=stripe");
            assert!(!saved.step_args[0].contains("whsec_never_persist_me"));

            let snapshot = ws.build_config_snapshot();
            assert_eq!(snapshot.pipeline_step_args[0], "provider=stripe");
            assert!(!snapshot.pipeline_step_args[0].contains("whsec_never_persist_me"));
        });
    });
}

fn decode_b64_for_test(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    out
}

#[gpui_kit::test]
fn loading_files_cannot_overwrite_new_edits_or_another_tab(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (ws, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), "source A").unwrap();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            ws.load_file_path(file.path().to_owned(), window, cx);
            ws.open_new_tab(window, cx);
            ws.primary_input
                .update(cx, |ed, cx| ed.set_value("tab B", window, cx));
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert_eq!(ws.primary_input.read(cx).text().to_string(), "tab B");
            ws.load_file_path(file.path().to_owned(), window, cx);
            ws.primary_input
                .update(cx, |ed, cx| ed.replace_all("new edit", window, cx));
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert_eq!(ws.primary_input.read(cx).text().to_string(), "new edit");
            assert!(ws.dirty);
            assert!(!ws.request_close(Some(ws.active_tab_id), window, cx));
            assert!(ws.close_pending);
        });
    });
}

#[gpui_kit::test]
fn failed_or_cancelled_run_has_no_exportable_output(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (ws, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert!(ws.output_editor.read(cx).text().len() > 0);
            ws.primary_input
                .update(cx, |ed, cx| ed.set_value("{", window, cx));
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert!(ws.last_error.is_some());
            assert_eq!(ws.output_editor.read(cx).text().len(), 0);
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            ws.pipeline_clear_steps(window, cx);
            ws.pipeline_add_step("base64-encode", window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert_eq!(ws.pipeline_traces.len(), 1);
            ws.pipeline_add_step("json-format", window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            assert!(ws.last_error.is_some());
            assert!(ws.pipeline_traces.is_empty());
            ws.pipeline_select_step(Some(0), window, cx);
            assert_eq!(ws.output_editor.read(cx).text().len(), 0);
            ws.pipeline_remove_step(1, window, cx);
            ws.cancel_execution(cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(!ws.read(cx).is_running);
        assert_eq!(ws.read(cx).output_editor.read(cx).text().len(), 0);
    });
}

#[gpui_kit::test]
fn pipelines_and_opt_in_drafts_restore_by_tab_index(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    let config = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            ws.pipeline_clear_steps(window, cx);
            ws.pipeline_add_step("base64-encode", window, cx);
            let a = ws.active_tab_id;
            let editor = ws.primary_input.clone();
            ws.open_new_tab(window, cx);
            let b = ws.active_tab_id;
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            ws.pipeline_clear_steps(window, cx);
            ws.pipeline_add_step("json-format", window, cx);
            ws.set_pipeline_step_arg(0, "indent=4 sort_keys".into(), window, cx);
            assert!(ws.pipeline_cli_command().is_err());
            ws.set_pipeline_step_arg(0, "indent=4".into(), window, cx);
            ws.edit_step(0, window, cx);
            ws.set_bool_option("sort_keys", true, window, cx);
            let command = ws.pipeline_cli_command().unwrap();
            assert!(command.contains("sort_keys=true"));
            assert!(command.contains("indent=4"));
            ws.primary_input.update(cx, |ed, cx| {
                ed.set_value("draft B", window, cx);
                ed.set_selected_range(3..3, cx);
            });
            ws.inputs_changed(true, false, window, cx);
            ws.activate_tab(a, window, cx);
            assert_eq!(ws.pipeline_steps, ["base64-encode"]);
            assert_eq!(editor, ws.primary_input);
            ws.activate_tab(b, window, cx);
            assert_eq!(ws.pipeline_steps, ["json-format"]);
            assert!(!serde_json::to_string(&ws.build_config_snapshot())
                .unwrap()
                .contains("draft B"));
            ws.set_restore_inputs(true, cx);
            let cfg = ws.build_config_snapshot();
            let data = serde_json::to_vec(&cfg).unwrap();
            serde_json::from_slice::<WorkspaceConfig>(&data).unwrap()
        })
    });
    cx.update(|window, cx| {
        use gpui_kit::AppContext;
        let restored = cx.new(|cx| FerKitWorkspace::new_for_test(config, window, cx));
        let ws = restored.read(cx);
        assert_eq!(ws.primary_input.read(cx).text().to_string(), "draft B");
        assert_eq!(ws.primary_input.read(cx).cursor(), 3);
        assert_eq!(ws.pipeline_steps, ["json-format"]);
        assert!(ws
            .pipeline_cli_command()
            .unwrap()
            .contains("sort_keys=true"));
    });
}

#[gpui_kit::test]
fn large_diff_compares_files_instead_of_previews(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    let tmp = tempfile::tempdir().unwrap();
    let left = tmp.path().join("a.txt");
    let right = tmp.path().join("b.txt");
    let common = "0123456789abcdef".repeat(1024) + "\n";
    let common = common.repeat(1024);
    std::fs::write(&left, format!("{common}before\n")).unwrap();
    std::fs::write(&right, format!("{common}after\n")).unwrap();
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("text-diff", false, window, cx);
            ws.handle_external_paths_drop(&[left, right], window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert!(ws.pending_binary_file.is_some() && ws.right_file.is_some());
            assert!(ws.primary_input.read(cx).text().len() < 32768);
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.last_error.is_none(), "{:?}", ws.last_error);
        let patch = ws.output_editor.read(cx).text().to_string();
        assert!(patch.contains("-before") && patch.contains("+after"));
    });
}

#[test]
fn recipe_import_validates_and_redacts_sensitive_options() {
    let registry = ferkit_core::ToolRegistry::with_builtin_tools();
    let parse = |s: &str| super::pipeline::parse_recipe(s.as_bytes(), &registry);
    assert!(parse(r#"{"name":"bad","steps":["unknown"]}"#).is_err());
    assert!(parse(r#"{"name":"bad","steps":["json-format"],"step_args":["indent=no"]}"#).is_err());
    let safe = parse(
        r#"{"name":"test","steps":["webhook-verify"],"step_args":["provider=stripe secret=demo"]}"#,
    )
    .unwrap();
    assert_eq!(safe.step_args, ["provider=stripe"]);
    assert!(super::io::parse_hotkey_combo("Ctrl+Shift+P").is_some());
    assert!(super::io::parse_hotkey_combo("Ctrl+K+F").is_none());
}

#[test]
fn keystroke_capture_formats_json_and_executes_keycode_info() {
    use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};
    use gpui_kit::Keystroke;

    let keystroke = Keystroke::parse("ctrl-shift-k").expect("valid keystroke");
    let json = super::actions::format_keystroke_event_json(&keystroke, true, true)
        .expect("non-empty keystroke must serialize");
    let reg = ToolRegistry::with_builtin_tools();
    let tool = reg.get("keycode-info").expect("keycode-info registered");
    let out = tool
        .execute(
            &ToolInput::from_text(json),
            &ToolOptions::new(),
            &CancellationToken::new(),
        )
        .expect("keycode-info must accept captured keystroke JSON");
    let parsed: serde_json::Value =
        serde_json::from_str(&out.text).expect("keycode-info output must be JSON");
    assert_eq!(parsed["kind"], "down");
    assert_eq!(parsed["key"], "K");
    assert_eq!(parsed["repeat"], true);
    assert_eq!(parsed["shortcut"], "Ctrl+Shift+K");

    let mut empty = keystroke;
    empty.key.clear();
    assert!(super::actions::format_keystroke_event_json(&empty, true, false).is_none());
}

#[gpui_kit::test]
fn inactive_tab_heavy_cache_lru_eviction_keeps_newest_three(cx: &mut TestAppContext) {
    use std::sync::Arc;

    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();

    // Create 6 tabs total and seed each tab with a heavy cache (`encoded_output`) before switching away.
    let tab_ids: Vec<u64> = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            let mut ids = vec![ws.active_tab_id];
            ws.encoded_output = Some(Arc::new(vec![1u8; 64]));
            ws.last_duration_ms = Some(1.0);
            for i in 2u8..=6u8 {
                ws.open_new_tab(window, cx);
                ids.push(ws.active_tab_id);
                ws.encoded_output = Some(Arc::new(vec![i; 64]));
                ws.last_duration_ms = Some(1.0);
            }
            ids
        })
    });
    assert_eq!(tab_ids.len(), 6);

    // Tab 6 is active (retains heavy cache in `ws.encoded_output`).
    // Tabs 5, 4, 3 are the 3 most recently parked inactive tabs (retain `tab.cache.has_heavy_cache()`).
    // Tabs 1 and 2 are the oldest inactive tabs (evicted!).
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.active_tab_id, tab_ids[5]);
        assert!(ws.encoded_output.is_some());

        let tab_by_id = |id: u64| ws.tabs.iter().find(|t| t.tab_id == id).expect("tab exists");
        assert!(
            !tab_by_id(tab_ids[0]).cache.has_heavy_cache(),
            "oldest inactive tab #1 must have its heavy cache evicted"
        );
        assert!(tab_by_id(tab_ids[0]).cache_evicted);
        assert!(
            !tab_by_id(tab_ids[1]).cache.has_heavy_cache(),
            "second oldest inactive tab #2 must have its heavy cache evicted"
        );
        assert!(tab_by_id(tab_ids[1]).cache_evicted);

        for &recent_id in &tab_ids[2..5] {
            assert!(
                tab_by_id(recent_id).cache.has_heavy_cache(),
                "recent inactive tab {recent_id} must retain its heavy cache"
            );
            assert!(!tab_by_id(recent_id).cache_evicted);
        }
    });

    // Switching back to an evicted tab with `auto_run = true` re-runs automatically.
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.set_auto_run(true, window, cx);
            ws.activate_tab(tab_ids[0], window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.active_tab_id, tab_ids[0]);
        assert!(ws.last_error.is_none());
        assert!(ws.output_editor.read(cx).text().len() > 0);
    });
}

#[gpui_kit::test]
fn execution_history_redacts_secrets_replays_and_appends_to_pipeline(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    // 1. Run `webhook-verify` with both non-secret (`provider`) and secret (`secret`) options.
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.clear_execution_history(cx);
            ws.select_tool("webhook-verify", false, window, cx);
            ws.set_select_option("provider", "github".to_owned(), window, cx);
            ws.set_text_option(
                "secret",
                "whsec_never_record_in_history".to_owned(),
                window,
                cx,
            );
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let head = ws
            .execution_history
            .first()
            .expect("webhook-verify run should be recorded in execution history");
        assert_eq!(head.tool_id, "webhook-verify");
        assert_eq!(
            head.options.get("provider"),
            Some(&serde_json::json!("github"))
        );
        assert!(
            !head.options.contains_key("secret"),
            "secret option must be stripped from execution history"
        );
        let snapshot_json = serde_json::to_string(&ws.build_config_snapshot()).unwrap();
        assert!(!snapshot_json.contains("whsec_never_record_in_history"));
    });

    // 2. Run `json-format` with non-default `indent=4`, then reset indent to 2 and replay from history.
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("json-format", false, window, cx);
            ws.set_int_option("indent", 4, window, cx);
            ws.trigger_execute_immediate(window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert_eq!(ws.execution_history[0].tool_id, "json-format");
            assert_eq!(
                ws.execution_history[0].options.get("indent"),
                Some(&serde_json::json!(4))
            );
            ws.set_int_option("indent", 2, window, cx);
            assert_eq!(
                ws.option_values
                    .get("json-format")
                    .map(|o| o.get_i64("indent", -1)),
                Some(2)
            );

            // Replay entry 0 (`json-format` with `indent=4`).
            ws.replay_history_entry(0, window, cx);
            assert_eq!(ws.active_tool_id, "json-format");
            assert_eq!(
                ws.option_values
                    .get("json-format")
                    .map(|o| o.get_i64("indent", -1)),
                Some(4)
            );

            // Append entry 0 to Pipeline canvas and verify step + sanitized args.
            let prev_len = ws.pipeline_steps.len();
            ws.add_history_entry_to_pipeline(0, window, cx);
            assert_eq!(ws.active_tool_id, PIPELINE_TARGET_ID);
            assert_eq!(ws.pipeline_steps.len(), prev_len + 1);
            assert_eq!(
                ws.pipeline_steps.last().map(String::as_str),
                Some("json-format")
            );
            assert!(ws
                .pipeline_step_args
                .last()
                .is_some_and(|args| args.contains("indent=4")));

            ws.clear_execution_history(cx);
            assert!(ws.execution_history.is_empty());
        });
        let _ = window.draw(cx);
    });
}

#[gpui_kit::test]
fn project_recipes_auto_discovery_and_load(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    let tmp = tempfile::tempdir().expect("tempdir");
    let recipes_dir = tmp.path().join(".ferkit").join("recipes");
    std::fs::create_dir_all(&recipes_dir).expect("create .ferkit/recipes");
    std::fs::write(
        recipes_dir.join("decode-json.json"),
        r#"{
            "name": "Project Decode JSON",
            "steps": ["base64-decode", "json-format"],
            "step_args": ["", "indent=4 sort_keys=true"]
        }"#,
    )
    .expect("write project recipe");

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
            ws.reload_project_recipes_from(tmp.path(), cx);
            assert_eq!(ws.project_recipes.len(), 1);
            assert_eq!(ws.project_recipes[0].name, "Project Decode JSON");

            ws.pipeline_load_project_recipe(0, window, cx);
            assert_eq!(
                ws.pipeline_steps,
                vec!["base64-decode".to_owned(), "json-format".to_owned()]
            );
            assert_eq!(
                ws.pipeline_step_args,
                vec![String::new(), "indent=4 sort_keys=true".to_owned()]
            );
        });
        window.refresh();
        let _ = window.draw(cx);
    });
}

#[gpui_kit::test]
fn toggle_archive_extract_path_updates_extract_json_option_array(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("archive-inspect", false, window, cx);

            ws.toggle_archive_extract_path("src/main.rs".to_owned(), window, cx);
            let raw = ws
                .option_values
                .get("archive-inspect")
                .map(|o| o.get_str("extract", "").to_owned())
                .unwrap_or_default();
            let parsed: Vec<String> = serde_json::from_str(&raw).expect("valid JSON array");
            assert_eq!(parsed, vec!["src/main.rs".to_owned()]);
            if let Some(input) = ws.text_option_inputs.get("extract") {
                assert_eq!(input.read(cx).value().as_str(), raw.as_str());
            }

            ws.toggle_archive_extract_path("README.md".to_owned(), window, cx);
            let raw = ws
                .option_values
                .get("archive-inspect")
                .map(|o| o.get_str("extract", "").to_owned())
                .unwrap_or_default();
            let parsed: Vec<String> = serde_json::from_str(&raw).expect("valid JSON array");
            assert_eq!(
                parsed,
                vec!["src/main.rs".to_owned(), "README.md".to_owned()]
            );

            ws.toggle_archive_extract_path("src/main.rs".to_owned(), window, cx);
            let raw = ws
                .option_values
                .get("archive-inspect")
                .map(|o| o.get_str("extract", "").to_owned())
                .unwrap_or_default();
            let parsed: Vec<String> = serde_json::from_str(&raw).expect("valid JSON array");
            assert_eq!(parsed, vec!["README.md".to_owned()]);

            ws.toggle_archive_extract_path("README.md".to_owned(), window, cx);
            let raw = ws
                .option_values
                .get("archive-inspect")
                .map(|o| o.get_str("extract", "").to_owned())
                .unwrap_or_default();
            assert_eq!(
                raw, "[]",
                "removing last path must reset extract option to valid empty JSON array"
            );
            if let Some(input) = ws.text_option_inputs.get("extract") {
                assert_eq!(input.read(cx).value().as_str(), "[]");
            }
        });
    });
}

#[gpui_kit::test]
fn apply_interactive_crop_rect_updates_image_crop_options(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(
            WorkspaceConfig {
                auto_run: false,
                ..Default::default()
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("image-crop", false, window, cx);
            ws.apply_interactive_crop_rect(12, 24, 128, 96, window, cx);

            let opts = ws
                .option_values
                .get("image-crop")
                .expect("image-crop options exist");
            assert_eq!(opts.get_i64("x", -1), 12);
            assert_eq!(opts.get_i64("y", -1), 24);
            assert_eq!(opts.get_i64("width", -1), 128);
            assert_eq!(opts.get_i64("height", -1), 96);

            for (key, expected) in [("x", "12"), ("y", "24"), ("width", "128"), ("height", "96")] {
                if let Some(input) = ws.int_option_inputs.get(key) {
                    assert_eq!(input.read(cx).value().as_str(), expected);
                }
            }

            ws.apply_interactive_crop_rect(0, 0, 0, 0, window, cx);
            let opts = ws
                .option_values
                .get("image-crop")
                .expect("image-crop options exist");
            assert_eq!(opts.get_i64("x", -1), 0);
            assert_eq!(opts.get_i64("y", -1), 0);
            assert_eq!(opts.get_i64("width", -1), 0);
            assert_eq!(opts.get_i64("height", -1), 0);
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn output_preview_for_tool_builds_specialized_file_doc_and_image_previews(cx: &mut TestAppContext) {
    use std::io::{Cursor, Write as _};

    use ferkit_core::{
        CancellationToken, OptionValue, PreviewKind, ToolInput, ToolOptions, ToolOutput,
        ToolRegistry,
    };
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use crate::views::file_views::FileDocPreview;
    use crate::views::image_views::InteractiveImagePreview;
    use crate::views::preview::{output_preview_for_tool, VisualPreview};

    cx.update(gpui_kit::init);
    let svg_renderer = cx.update(|cx| cx.svg_renderer());
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    let run_sample = |tool_id: &str| -> (ToolOutput, PreviewKind) {
        let tool = reg.get(tool_id).expect("tool registered");
        let sample = tool.sample_input().expect("tool has default sample");
        let mut opts = ToolOptions::new();
        for (k, v) in sample.options {
            opts.insert(k, v);
        }
        let input = if tool.is_two_pane() {
            ToolInput::from_pair(sample.left.into_owned(), sample.right.into_owned())
        } else {
            ToolInput::from_text(sample.left.into_owned())
        };
        let out = tool
            .execute(&input, &opts, &cancel)
            .expect("sample execution succeeds");
        (out, tool.preview_kind(&opts))
    };

    // 1. archive-inspect -> ArchiveTree
    let (mut archive_out, archive_kind) = run_sample("archive-inspect");
    let archive_preview = output_preview_for_tool(
        "archive-inspect",
        &mut archive_out,
        archive_kind,
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            archive_preview,
            Some(VisualPreview::FileDoc(FileDocPreview::ArchiveTree(_)))
        ),
        "archive-inspect must produce ArchiveTree preview"
    );

    // 2. directory-diff -> DirectoryDiffTree
    let (mut dir_diff_out, dir_diff_kind) = run_sample("directory-diff");
    let dir_diff_preview = output_preview_for_tool(
        "directory-diff",
        &mut dir_diff_out,
        dir_diff_kind,
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            dir_diff_preview,
            Some(VisualPreview::FileDoc(FileDocPreview::DirectoryDiffTree(_)))
        ),
        "directory-diff must produce DirectoryDiffTree preview"
    );

    // 3. duplicate-files -> DuplicateGroups
    let (mut dup_out, dup_kind) = run_sample("duplicate-files");
    let dup_preview = output_preview_for_tool(
        "duplicate-files",
        &mut dup_out,
        dup_kind,
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            dup_preview,
            Some(VisualPreview::FileDoc(FileDocPreview::DuplicateGroups(_)))
        ),
        "duplicate-files must produce DuplicateGroups preview"
    );

    // 4. image-palette -> InteractiveImagePreview::Palette
    let (mut palette_out, palette_kind) = run_sample("image-palette");
    let palette_preview = output_preview_for_tool(
        "image-palette",
        &mut palette_out,
        palette_kind,
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            palette_preview,
            Some(VisualPreview::InteractiveImage(
                InteractiveImagePreview::Palette { .. }
            ))
        ),
        "image-palette must produce InteractiveImage::Palette preview"
    );

    // 5. image-compress -> InteractiveImagePreview::Compare & image-crop -> Crop
    let png_bytes = {
        let qr = reg.get("qr-generate").expect("qr-generate registered");
        let mut opts = ToolOptions::new();
        opts.insert("render", OptionValue::Text("png-data-uri".to_owned()));
        let uri = qr
            .execute(&ToolInput::from_text("pdf-page"), &opts, &cancel)
            .expect("qr-generate png-data-uri")
            .text;
        let b64 = uri
            .strip_prefix("data:image/png;base64,")
            .expect("png data uri prefix");
        decode_b64_for_test(b64)
    };
    let (mut compress_out, compress_kind) = run_sample("image-compress");
    let compress_preview = output_preview_for_tool(
        "image-compress",
        &mut compress_out,
        compress_kind,
        Some(&png_bytes),
        &svg_renderer,
    );
    assert!(
        matches!(
            compress_preview,
            Some(VisualPreview::InteractiveImage(
                InteractiveImagePreview::Compare { .. }
            ))
        ),
        "image-compress with source bytes must produce InteractiveImage::Compare preview"
    );
    let (mut crop_out, crop_kind) = run_sample("image-crop");
    let crop_preview = output_preview_for_tool(
        "image-crop",
        &mut crop_out,
        crop_kind,
        Some(&png_bytes),
        &svg_renderer,
    );
    assert!(
        matches!(
            crop_preview,
            Some(VisualPreview::InteractiveImage(
                InteractiveImagePreview::Crop { .. }
            ))
        ),
        "image-crop with source bytes must produce InteractiveImage::Crop preview"
    );

    // 6. multi-page pdf-to-image -> FileDocPreview::PdfPages
    let mut zip_buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut zip_buf);
        let file_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer
            .start_file("page-001.png", file_opts)
            .expect("start page-001.png");
        writer.write_all(&png_bytes).expect("write page-001.png");
        writer
            .start_file("page-002.png", file_opts)
            .expect("start page-002.png");
        writer.write_all(&png_bytes).expect("write page-002.png");
        writer.finish().expect("finish zip");
    }
    let mut pdf_out = ToolOutput::with_structured(
        "Rendered 2 PDF pages",
        serde_json::json!({ "dpi": 144, "pages": 2 }),
    )
    .with_binary(zip_buf.into_inner(), "application/zip");
    let pdf_preview = output_preview_for_tool(
        "pdf-to-image",
        &mut pdf_out,
        PreviewKind::Image,
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            pdf_preview,
            Some(VisualPreview::FileDoc(FileDocPreview::PdfPages(ref data)))
                if data.pages.len() == 2
        ),
        "multi-page pdf-to-image must produce PdfPages preview with 2 pages"
    );

    // 6. >256 KiB markdown-preview -> FileDocPreview::MarkdownChunks
    let md_tool = reg
        .get("markdown-preview")
        .expect("markdown-preview registered");
    let mut large_md = String::with_capacity(280 * 1024);
    let para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(12);
    for section in 1..=450 {
        large_md.push_str(&format!("# Section {section}\n\n{para}\n\n"));
    }
    assert!(large_md.len() > 256 * 1024);
    let md_opts = ToolOptions::new();
    let mut md_out = md_tool
        .execute(&ToolInput::from_text(large_md), &md_opts, &cancel)
        .expect("markdown-preview large doc succeeds");
    let md_preview = output_preview_for_tool(
        "markdown-preview",
        &mut md_out,
        md_tool.preview_kind(&md_opts),
        None,
        &svg_renderer,
    );
    assert!(
        matches!(
            md_preview,
            Some(VisualPreview::FileDoc(FileDocPreview::MarkdownChunks(ref data)))
                if data.total_bytes > 256 * 1024
                    && data.chunks.len() >= 2
                    && !data.headings.is_empty()
                    && data.headings.last().is_some_and(|(_, _, chunk_idx)| *chunk_idx > 0)
        ),
        ">256 KiB markdown-preview must produce chunked MarkdownChunks preview with TOC headings spanning chunks"
    );
}

#[test]
fn is_probably_binary_extension_covers_office_data_archive_db_and_cert_formats() {
    use std::path::Path;

    for name in [
        "report.xlsx",
        "legacy.xls",
        "sheet.ods",
        "events.parquet",
        "photo.avif",
        "bundle.tgz",
        "archive.7z",
        "logs.xz",
        "backup.bz2",
        "deck.pptx",
        "app.sqlite",
        "local.db",
        "cert.der",
        "identity.p12",
        "signing.pfx",
        "UPPER.PARQUET",
        "Mixed.Xlsx",
    ] {
        assert!(
            super::io::is_probably_binary_extension(Path::new(name)),
            "expected `{name}` to be classified as binary"
        );
    }

    for text_name in ["data.json", "notes.txt", "main.rs", "README"] {
        assert!(
            !super::io::is_probably_binary_extension(Path::new(text_name)),
            "expected `{text_name}` to remain text-inspectable"
        );
    }
}

#[gpui_kit::test]
fn pdf_merge_multi_file_attach_reorder_remove_execute_and_tab_parking(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    let reg = ferkit_core::ToolRegistry::with_builtin_tools();
    let sample_uri = reg
        .get("pdf-inspect")
        .expect("pdf-inspect registered")
        .sample_input()
        .expect("pdf-inspect has sample")
        .left;
    let b64 = sample_uri
        .strip_prefix("data:application/pdf;base64,")
        .expect("pdf data uri prefix");
    let pdf_bytes = decode_b64_for_test(b64);

    let tmp = tempfile::tempdir().expect("tempdir");
    let pdf_a = tmp.path().join("first.pdf");
    let pdf_b = tmp.path().join("second.pdf");
    let pdf_c = tmp.path().join("third.pdf");
    std::fs::write(&pdf_a, &pdf_bytes).expect("write first.pdf");
    std::fs::write(&pdf_b, &pdf_bytes).expect("write second.pdf");
    std::fs::write(&pdf_c, &pdf_bytes).expect("write third.pdf");

    // Attach 3 PDFs via lightweight multi-file metadata path (never base64-encoding into primary_input)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("pdf-merge", false, window, cx);
            ws.handle_external_paths_drop(
                &[pdf_a.clone(), pdf_b.clone(), pdf_c.clone()],
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();

    let tab_pdf_id = cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert_eq!(ws.pending_multi_files.len(), 3);
            assert!(ws.pending_binary_file.is_none());
            assert_eq!(ws.pending_multi_files[0].path, pdf_a);
            assert_eq!(ws.pending_multi_files[1].path, pdf_b);
            assert_eq!(ws.pending_multi_files[2].path, pdf_c);
            assert_eq!(ws.pending_multi_files[0].bytes_len, pdf_bytes.len());
            let primary_text = ws.primary_input.read(cx).text().to_string();
            assert!(
                !primary_text.contains("data:application/pdf;base64,"),
                "pdf-merge multi-file attach must NOT base64-encode PDFs into primary_input"
            );
            assert!(
                ws.last_error.is_none(),
                "pdf-merge MultiFile execution failed: {:?}",
                ws.last_error
            );
            assert!(
                ws.encoded_output
                    .as_ref()
                    .is_some_and(|b| b.starts_with(b"%PDF-")),
                "pdf-merge MultiFile must produce a real PDF binary output"
            );

            // Reorder: move index 0 down -> [b, a, c], then move index 2 up -> [b, c, a]
            ws.move_multi_file_down(0, window, cx);
            assert_eq!(ws.pending_multi_files[0].path, pdf_b);
            assert_eq!(ws.pending_multi_files[1].path, pdf_a);
            ws.move_multi_file_up(2, window, cx);
            assert_eq!(ws.pending_multi_files[1].path, pdf_c);
            assert_eq!(ws.pending_multi_files[2].path, pdf_a);

            // Remove index 1 (pdf_c) -> [b, a]
            ws.remove_multi_file(1, window, cx);
            assert_eq!(ws.pending_multi_files.len(), 2);
            assert_eq!(ws.pending_multi_files[0].path, pdf_b);
            assert_eq!(ws.pending_multi_files[1].path, pdf_a);

            let tab_id = ws.active_tab_id;
            // Park into inactive tab and verify clean isolation
            ws.open_new_tab(window, cx);
            assert!(ws.pending_multi_files.is_empty());
            ws.activate_tab(tab_id, window, cx);
            assert_eq!(ws.pending_multi_files.len(), 2);
            assert_eq!(ws.pending_multi_files[0].path, pdf_b);
            assert_eq!(ws.pending_multi_files[1].path, pdf_a);
            tab_id
        })
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            assert_eq!(ws.active_tab_id, tab_pdf_id);
            assert!(ws.last_error.is_none(), "{:?}", ws.last_error);
            assert!(ws
                .encoded_output
                .as_ref()
                .is_some_and(|b| b.starts_with(b"%PDF-")));
            ws.clear_multi_files(window, cx);
            assert!(ws.pending_multi_files.is_empty());
        });
        let _ = window.draw(cx);
    });
}

#[gpui_kit::test]
fn binary_file_drop_smart_detect_suggests_and_switches_tool(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    let reg = ferkit_core::ToolRegistry::with_builtin_tools();
    let sample_uri = reg
        .get("pdf-inspect")
        .expect("pdf-inspect registered")
        .sample_input()
        .expect("pdf-inspect has sample")
        .left;
    let b64 = sample_uri
        .strip_prefix("data:application/pdf;base64,")
        .expect("pdf data uri prefix");
    let pdf_bytes = decode_b64_for_test(b64);

    let tmp = tempfile::tempdir().expect("tempdir");
    let pdf_path = tmp.path().join("dropped.pdf");
    std::fs::write(&pdf_path, &pdf_bytes).expect("write dropped.pdf");

    // Drop a PDF while active tool is `json-format` (does not accept binary input)
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.select_tool("json-format", false, window, cx);
            ws.handle_external_paths_drop(std::slice::from_ref(&pdf_path), window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, _cx| {
            let suggestion = ws
                .dropped_file_suggestion
                .as_ref()
                .expect("expected binary drop smart-detect suggestion");
            assert_eq!(suggestion.0, pdf_path);
            assert_eq!(suggestion.1.tool_id, "pdf-inspect");
        });
        window.refresh();
        let _ = window.draw(cx);
    });

    // One-click switch loads the dropped PDF directly into `pdf-inspect`
    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.apply_dropped_file_suggestion(window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.active_tool_id, "pdf-inspect");
        assert!(ws.dropped_file_suggestion.is_none());
        assert_eq!(
            ws.pending_binary_file.as_ref().map(|b| b.path.as_path()),
            Some(pdf_path.as_path())
        );
        assert!(
            ws.last_error.is_none(),
            "pdf-inspect after drop switch failed: {:?}",
            ws.last_error
        );
        assert!(ws.output_editor.read(cx).text().len() > 0);
        let _ = window.draw(cx);
    });
}

#[gpui_kit::test]
fn interactive_workspace_callbacks_update_selection_options_and_filters(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (workspace, cx) = cx.add_window_view(|window, cx| {
        FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
    });
    cx.run_until_parked();

    cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            // 1. apply_primary_input_text + select_primary_range
            ws.select_tool("json-format", false, window, cx);
            ws.apply_primary_input_text(r#"{"hello":"world"}"#.to_owned(), window, cx);
            assert_eq!(
                ws.primary_input.read(cx).text().to_string(),
                r#"{"hello":"world"}"#
            );
            ws.select_primary_range(2..7, window, cx);
            assert_eq!(ws.primary_input.read(cx).selected_range(), 2..7);
            // Out-of-bounds range is safely ignored
            ws.select_primary_range(0..999, window, cx);
            assert_eq!(ws.primary_input.read(cx).selected_range(), 2..7);

            // 2. apply_active_int_option & apply_active_str_option
            ws.apply_active_int_option("indent", 4, window, cx);
            assert_eq!(
                ws.option_values
                    .get("json-format")
                    .map(|o| o.get_i64("indent", -1)),
                Some(4)
            );

            ws.select_tool("base-codec", false, window, cx);
            ws.apply_active_str_option("mode", "decode".to_owned(), window, cx);
            assert_eq!(
                ws.option_values
                    .get("base-codec")
                    .map(|o| o.get_str("mode", "").to_owned()),
                Some("decode".to_owned())
            );

            // 3. toggle_breaking_only_filter & set_active_hex_diff_index + reset
            assert!(!ws.preview_breaking_only);
            ws.toggle_breaking_only_filter(cx);
            assert!(ws.preview_breaking_only);
            ws.set_active_hex_diff_index(5, cx);
            assert_eq!(ws.preview_hex_diff_index, 5);
            ws.reset_interactive_preview_state();
            assert!(!ws.preview_breaking_only);
            assert_eq!(ws.preview_hex_diff_index, 0);

            // 4. select_pair_ranges on two-pane tool
            ws.select_tool("text-diff", false, window, cx);
            ws.select_pair_ranges(Some(0..3), Some(1..4), window, cx);
            assert_eq!(ws.primary_input.read(cx).selected_range(), 0..3);
            assert_eq!(ws.secondary_input.read(cx).selected_range(), 1..4);
        });
    });
    cx.run_until_parked();
}
