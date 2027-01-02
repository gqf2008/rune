//! Tests that `PopupHost::open_shared` forwards app- and window-level `Tx` side-effect requests
//! (quit/relaunch, URLs, paths, file dialogs, trash, share, shared windows) to the owning parent
//! window, including when the popup closes in the same handler (#14056).

use std::path::PathBuf;
use std::sync::Arc;

use crate::{
    App, AppSpec, Cx, El, Env, FileDialogKind, FileDialogOptions, FileHandle, OpenUrlError,
    PathAction, PathRequest, Runtime, Share, ShareResult, SharedWindowSpec, Shell, Tx, col, el,
};

use super::super::super::{
    PopupDismissReason, PopupHost, PopupId, PopupOutcome, PopupPlacement, PopupSpec,
};

fn settle<S: 'static>(rt: &mut Runtime<S>) {
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn popup_spec() -> PopupSpec {
    PopupSpec::new(PopupPlacement::at_point(20.0, 20.0, (200.0, 320.0)))
        .dismiss_on_outside_click(false)
        .dismiss_on_parent_deactivate(false)
}

fn btn<S: 'static>(key: &'static str, on_press: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    el().key(key)
        .role("button")
        .label(key)
        .w(180.0)
        .h(18.0)
        .on_press(on_press)
}

#[derive(Default)]
struct State {
    host: PopupHost,
    popup: Option<PopupId>,
    url_results: Vec<Result<(), OpenUrlError>>,
    picked_handles: Vec<Option<String>>,
    opened_files: Vec<Option<PathBuf>>,
    saved_files: Vec<Option<PathBuf>>,
    opened_folders: Vec<Option<PathBuf>>,
    trashed: Vec<bool>,
    shared: Vec<ShareResult>,
}

fn win_view(_: &State, _: &mut Cx<State>) -> El {
    el().w_full().h_full()
}

fn popup_view(_: &State, _: &mut Cx<State>) -> El {
    col()
        .w_full()
        .h_full()
        .child(btn("open_url", |_: &mut State, tx| {
            tx.open_url("https://example.com/").unwrap();
        }))
        .child(btn("open_url_then", |_: &mut State, tx| {
            tx.open_url_then("https://example.com/cb", |s: &mut State, res, _| {
                s.url_results.push(res);
            })
            .unwrap();
        }))
        .child(btn("open_path", |_: &mut State, tx| {
            tx.open_path("/tmp/notes.txt").ok();
        }))
        .child(btn("reveal_path", |_: &mut State, tx| {
            tx.reveal_path("/tmp/notes.txt").ok();
        }))
        .child(btn("pick_file", |_: &mut State, tx| {
            tx.pick_file(FileDialogOptions::new(), |s: &mut State, res, _| {
                s.picked_handles.push(res.unwrap().map(|h| h.name().to_owned()));
            });
        }))
        .child(btn("open_file", |_: &mut State, tx| {
            tx.open_file(FileDialogOptions::new(), |s: &mut State, res, _| {
                s.opened_files.push(res.unwrap());
            });
        }))
        .child(btn("save_file", |_: &mut State, tx| {
            tx.save_file(FileDialogOptions::new(), |s: &mut State, res, _| {
                s.saved_files.push(res.unwrap());
            });
        }))
        .child(btn("open_folder", |_: &mut State, tx| {
            tx.open_folder(FileDialogOptions::new(), |s: &mut State, res, _| {
                s.opened_folders.push(res.unwrap());
            });
        }))
        .child(btn("trash", |_: &mut State, tx| {
            tx.trash_paths(["/tmp/old.txt"], |s: &mut State, res, _| {
                s.trashed.push(res.is_ok());
            })
            .ok();
        }))
        .child(btn("share", |_: &mut State, tx| {
            tx.share(Share::new().text("hello"), (10.0, 10.0), |s: &mut State, res, _| {
                s.shared.push(res);
            });
        }))
        .child(btn("open_win", |_: &mut State, tx| {
            let _ = tx.open_shared_window(SharedWindowSpec::new(
                "child",
                "Child",
                (200.0, 150.0),
                win_view,
            ));
        }))
        .child(btn("quit", |_: &mut State, tx| tx.quit()))
        .child(btn("relaunch", |_: &mut State, tx| tx.relaunch()))
        .child(btn("request_quit", |_: &mut State, tx| tx.request_quit()))
        .child(btn("close_only", |_: &mut State, tx| tx.close_window()))
}

fn open_popup(rt: &mut Runtime<State>, view: fn(&State, &mut Cx<State>) -> El) -> PopupId {
    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.host.open_shared(&popup_spec(), view) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    settle(rt);
    rt.state.popup.expect("popup id")
}

#[test]
fn shared_popup_forwards_shell_url_path_dialog_and_sibling_requests() {
    let app = App::new(AppSpec::new("main", (400.0, 400.0), State::default, win_view))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);
    let id = open_popup(&mut rt, popup_view);

    rt.state.host.simulate_click_key(id, "open_url").expect("click open_url");
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/"]);

    rt.state.host.simulate_click_key(id, "open_url_then").expect("click open_url_then");
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/cb"]);
    assert_eq!(rt.state.url_results, vec![Ok(())]);

    #[cfg(feature = "desktop-shell")]
    {
        rt.state.host.simulate_click_key(id, "open_path").expect("click open_path");
        rt.state.host.simulate_click_key(id, "reveal_path").expect("click reveal_path");
        settle(&mut rt);
        assert_eq!(
            rt.take_path_requests(),
            vec![
                PathRequest { path: PathBuf::from("/tmp/notes.txt"), action: PathAction::Open },
                PathRequest { path: PathBuf::from("/tmp/notes.txt"), action: PathAction::Reveal },
            ]
        );

        rt.state.host.simulate_click_key(id, "trash").expect("click trash");
        settle(&mut rt);
        let trash = rt.take_trash_requests();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].paths, vec![PathBuf::from("/tmp/old.txt")]);
        assert!(rt.complete_trash(trash[0].id, Ok(())));
        settle(&mut rt);
        assert_eq!(rt.state.trashed, vec![true]);
    }
    #[cfg(not(feature = "desktop-shell"))]
    let _ = (PathAction::Open, PathRequest { path: PathBuf::new(), action: PathAction::Open });

    rt.state.host.simulate_click_key(id, "pick_file").expect("click pick_file");
    settle(&mut rt);
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Open));
    assert!(rt.file_dialog_handles());
    rt.resolve_file_dialog_handle(Some(FileHandle::from_path("/tmp/doc.md"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.picked_handles, vec![Some("doc.md".to_owned())]);

    rt.state.host.simulate_click_key(id, "open_file").expect("click open_file");
    settle(&mut rt);
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Open));
    rt.resolve_file_dialog(Some(PathBuf::from("/tmp/a.txt"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.opened_files, vec![Some(PathBuf::from("/tmp/a.txt"))]);

    rt.state.host.simulate_click_key(id, "save_file").expect("click save_file");
    settle(&mut rt);
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Save));
    rt.resolve_file_dialog(Some(PathBuf::from("/tmp/out.txt"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.saved_files, vec![Some(PathBuf::from("/tmp/out.txt"))]);

    rt.state.host.simulate_click_key(id, "open_folder").expect("click open_folder");
    settle(&mut rt);
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Folder));
    rt.resolve_file_dialog(Some(PathBuf::from("/tmp/dir"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.opened_folders, vec![Some(PathBuf::from("/tmp/dir"))]);

    rt.state.host.simulate_click_key(id, "share").expect("click share");
    settle(&mut rt);
    let shown = rt.core_mut().take_share(Arc::new(|| {})).expect("forwarded share");
    shown.reply.send(Ok(None));
    settle(&mut rt);
    assert_eq!(rt.state.shared, vec![Ok(None)]);

    rt.state.host.simulate_click_key(id, "open_win").expect("click open_win");
    settle(&mut rt);
    assert_eq!(rt.shared_window_keys(), vec!["child"]);

    rt.state.host.simulate_click_key(id, "quit").expect("click quit");
    settle(&mut rt);
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));

    rt.state.host.simulate_click_key(id, "relaunch").expect("click relaunch");
    settle(&mut rt);
    assert_eq!(rt.take_shell_request(), Some(Shell::Relaunch));

    rt.state.host.simulate_click_key(id, "request_quit").expect("click request_quit");
    settle(&mut rt);
    assert!(rt.core_mut().take_quit_consent().is_some());

    // `tx.close_window()` stays on the popup and does not close the parent window.
    rt.state.host.simulate_click_key(id, "close_only").expect("click close_only");
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.take_shell_request(), None);
}

#[test]
fn shared_popup_forwards_requests_when_closing_in_same_handler() {
    fn closing_view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(btn("dismiss_and_ask", |s: &mut State, tx| {
                tx.open_url_then("https://example.com/dismissed", |s: &mut State, res, _| {
                    s.url_results.push(res);
                })
                .unwrap();
                tx.reveal_path("/tmp/dismissed.txt").ok();
                tx.open_file(FileDialogOptions::new(), |s: &mut State, res, _| {
                    s.opened_files.push(res.unwrap());
                });
                tx.quit();
                if let Some(id) = s.popup.take() {
                    s.host.dismiss(id, PopupDismissReason::Programmatic);
                }
            }))
            .child(btn("close_tx_and_ask", |_: &mut State, tx| {
                tx.open_url("https://example.com/closed-tx").unwrap();
                tx.save_file(FileDialogOptions::new(), |s: &mut State, res, _| {
                    s.saved_files.push(res.unwrap());
                });
                tx.close_window();
            }))
    }

    let app = App::new(AppSpec::new("main", (400.0, 400.0), State::default, win_view))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);

    let id = open_popup(&mut rt, closing_view);
    rt.state.host.simulate_click_key(id, "dismiss_and_ask").expect("click dismiss_and_ask");
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/dismissed"]);
    assert_eq!(rt.state.url_results, vec![Ok(())]);
    #[cfg(feature = "desktop-shell")]
    assert_eq!(
        rt.take_path_requests(),
        vec![PathRequest { path: PathBuf::from("/tmp/dismissed.txt"), action: PathAction::Reveal }]
    );
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Open));
    rt.resolve_file_dialog(Some(PathBuf::from("/tmp/after-dismiss.txt"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.opened_files, vec![Some(PathBuf::from("/tmp/after-dismiss.txt"))]);

    let id = open_popup(&mut rt, closing_view);
    rt.state.host.simulate_click_key(id, "close_tx_and_ask").expect("click close_tx_and_ask");
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.take_shell_request(), None, "close_window only closes the popup");
    assert_eq!(rt.take_url_requests(), vec!["https://example.com/closed-tx"]);
    assert_eq!(rt.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Save));
    rt.resolve_file_dialog(Some(PathBuf::from("/tmp/saved.txt"))).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.saved_files, vec![Some(PathBuf::from("/tmp/saved.txt"))]);
}

#[test]
fn shared_window_popup_host_forwards_requests_to_its_owning_window() {
    #[derive(Default)]
    struct Multi {
        hosts: [PopupHost; 2],
        popup: Option<PopupId>,
        opened: Vec<Option<PathBuf>>,
    }

    fn view(_: &Multi, _: &mut Cx<Multi>) -> El {
        el().w_full().h_full()
    }

    fn sec_popup(_: &Multi, _: &mut Cx<Multi>) -> El {
        col()
            .w_full()
            .h_full()
            .child(btn("go", |s: &mut Multi, tx| {
                tx.open_url("https://example.com/second").unwrap();
                tx.open_path("/tmp/second.txt").ok();
                tx.open_file(FileDialogOptions::new(), |s: &mut Multi, res, _| {
                    s.opened.push(res.unwrap());
                });
                tx.quit();
                if let Some(id) = s.popup.take() {
                    s.hosts[1].dismiss(id, PopupDismissReason::Programmatic);
                }
            }))
    }

    let mut app = App::new(AppSpec::new("first", (400.0, 400.0), Multi::default, view))
        .popup_host(|s| &mut s.hosts[0]);
    let _second = app.shared_window(
        SharedWindowSpec::new("second", "Second", (400.0, 400.0), view)
            .popup_host(|s| &mut s.hosts[1]),
    );
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);
    rt.with_window("second", settle).expect("second window");

    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.hosts[1].open_shared(&popup_spec(), sec_popup) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    rt.with_window("second", |w| {
        settle(w);
        let id = w.state.popup.expect("popup id");
        w.state.hosts[1].simulate_click_key(id, "go").expect("click go");
        settle(w);
        assert!(!w.state.hosts[1].has_live_popups());
        assert_eq!(w.take_url_requests(), vec!["https://example.com/second"]);
        #[cfg(feature = "desktop-shell")]
        assert_eq!(
            w.take_path_requests(),
            vec![PathRequest { path: PathBuf::from("/tmp/second.txt"), action: PathAction::Open }]
        );
        assert_eq!(w.take_shell_request(), Some(Shell::Quit));
        assert_eq!(w.file_dialog().map(|(k, _)| k), Some(FileDialogKind::Open));
        w.resolve_file_dialog(Some(PathBuf::from("/tmp/sec-picked.txt"))).unwrap();
        settle(w);
    })
    .expect("second window");
    assert_eq!(rt.state.opened, vec![Some(PathBuf::from("/tmp/sec-picked.txt"))]);
    assert!(rt.take_url_requests().is_empty(), "primary window did not steal secondary URL");
}

#[test]
fn shared_popup_defers_urls_and_paths_on_live_deferred_parent() {
    let app = App::new(AppSpec::new("main", (400.0, 400.0), State::default, win_view))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    rt.core_mut().host.open_urls_natively = true;
    rt.core_mut().host.defer_open_urls = true;
    settle(&mut rt);
    let id = open_popup(&mut rt, popup_view);

    rt.state.host.simulate_click_key(id, "open_url_then").expect("click open_url_then");
    #[cfg(feature = "desktop-shell")]
    rt.state.host.simulate_click_key(id, "open_path").expect("click open_path");
    settle(&mut rt);

    assert!(rt.take_url_requests().is_empty(), "live deferred parent must not record headless URL");
    assert!(rt.state.url_results.is_empty(), "callback waits for host launch, not popup");
    let pending_urls = rt.core_mut().host.take_pending_open_urls();
    assert_eq!(pending_urls.len(), 1);
    assert_eq!(pending_urls[0].url, "https://example.com/cb");
    assert!(pending_urls[0].opened.is_some());
    #[cfg(feature = "desktop-shell")]
    {
        assert!(rt.take_path_requests().is_empty());
        assert_eq!(
            rt.core_mut().host.take_pending_open_paths(),
            vec![PathRequest { path: PathBuf::from("/tmp/notes.txt"), action: PathAction::Open }]
        );
    }
}

#[test]
fn shared_popup_forwards_window_requests_and_frame_captures() {
    use crate::el::FullScreenRequest;
    use crate::frame::capture::CapturedData;
    use crate::{
        CaptureError, ColorScheme, FramePixels, Key, KeyEvent, Mods, PresentedOutcome,
        ResizeAnchor, TitlebarAction, WindowBackdrop,
    };

    #[derive(Default)]
    struct WinState {
        host: PopupHost,
        popup: Option<PopupId>,
        captures: Vec<Result<(u32, u32), CaptureError>>,
        presented: Vec<PresentedOutcome>,
    }

    fn root(_: &WinState, _: &mut Cx<WinState>) -> El {
        el().w_full().h_full()
    }

    fn win_popup(_: &WinState, _: &mut Cx<WinState>) -> El {
        col()
            .w_full()
            .h_full()
            .child(btn("capture", |_: &mut WinState, tx| {
                tx.capture_frame(|s: &mut WinState, res, _| {
                    s.captures.push(res.map(|px| (px.width, px.height)));
                });
                tx.after_presented(|s: &mut WinState, outcome, _| {
                    s.presented.push(outcome);
                });
            }))
            .child(btn("title", |_: &mut WinState, tx| tx.set_title("changed")))
            .child(btn("full_on", |_: &mut WinState, tx| tx.set_full_screen(true)))
            .child(btn("full_toggle", |_: &mut WinState, tx| tx.toggle_full_screen()))
            .child(btn("max", |_: &mut WinState, tx| tx.toggle_maximized()))
            .child(btn("min", |_: &mut WinState, tx| tx.minimize()))
            .child(btn("chrome", |_: &mut WinState, tx| {
                tx.set_color_scheme(ColorScheme::Dark);
                tx.set_window_backdrop(WindowBackdrop::Mica);
                tx.set_window_transparent(true);
                tx.set_window_opacity(0.75);
                tx.set_resize_anchor(ResizeAnchor::Center);
                tx.set_window_size_limits(Some((200.0, 150.0)), Some((1200.0, 900.0)));
                tx.set_window_aspect_ratio(Some((16.0, 9.0)));
                tx.set_keep_awake(true);
                tx.set_inhibit_shortcuts(true);
                tx.set_represented_file(Some(PathBuf::from("/tmp/doc.rs")));
                tx.set_document_edited(true);
                tx.set_confirm_leave(true);
                tx.instant();
                tx.resize_window((640.0, 480.0));
                tx.center_window();
                tx.drag_window();
                tx.request_urgent_frame();
            }))
            .child(
                el().key("key_item")
                    .w(180.0)
                    .h(18.0)
                    .focusable(true)
                    .on_key(|_: &mut WinState, _, tx| {
                        tx.set_title("from-key");
                        tx.capture_frame(|s: &mut WinState, res, _| {
                            s.captures.push(res.map(|px| (px.width, px.height)));
                        });
                        tx.set_full_screen(false);
                        tx.toggle_maximized();
                        tx.minimize();
                        true
                    }),
            )
            .child(btn("close_and_ask", |_: &mut WinState, tx| {
                tx.set_title("after-close");
                tx.set_full_screen(true);
                tx.capture_frame(|s: &mut WinState, res, _| {
                    s.captures.push(res.map(|px| (px.width, px.height)));
                });
                tx.close_window();
            }))
    }

    let app = App::new(AppSpec::new("main", (400.0, 400.0), WinState::default, root))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);

    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.host.open_shared(&popup_spec(), win_popup) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    settle(&mut rt);
    let id = rt.state.popup.expect("popup id");

    rt.state.host.simulate_click_key(id, "capture").expect("click capture");
    settle(&mut rt);
    let pending = rt.core_mut().take_frame_captures();
    assert_eq!(pending.len(), 1, "capture_frame forwarded to parent window");
    let px = FramePixels { width: 2, height: 1, scale: 1.0, rgba: Arc::from([255u8; 8]) };
    rt.core_mut().answer_frame_capture(pending[0].id, Ok(CapturedData::Srgb8(px)));
    let pres = rt.core_mut().take_after_presented();
    assert_eq!(pres.len(), 1, "after_presented forwarded to parent window");
    rt.core_mut().answer_after_presented(pres[0], PresentedOutcome::Presented(None));
    settle(&mut rt);
    assert_eq!(rt.state.captures, vec![Ok((2, 1))]);
    assert_eq!(rt.state.presented, vec![PresentedOutcome::Presented(None)]);

    rt.state.host.simulate_click_key(id, "title").expect("click title");
    rt.state.host.simulate_click_key(id, "full_on").expect("click full_on");
    rt.state.host.simulate_click_key(id, "max").expect("click max");
    rt.state.host.simulate_click_key(id, "min").expect("click min");
    settle(&mut rt);
    assert_eq!(rt.core_mut().host.window_title.take_change(), Some("changed"));
    assert_eq!(rt.take_full_screen_request(), Some(FullScreenRequest::Set(true)));
    assert!(rt.take_toggle_maximized());
    assert!(rt.core().host.minimize.field());
    rt.ignore_minimize("test");

    rt.state.host.simulate_click_key(id, "full_toggle").expect("click full_toggle");
    rt.state.host.simulate_click_key(id, "chrome").expect("click chrome");
    settle(&mut rt);
    assert_eq!(rt.take_full_screen_request(), Some(FullScreenRequest::Toggle));
    assert_eq!(rt.core_mut().host.window_color_scheme.take(), Some(ColorScheme::Dark));
    assert_eq!(rt.core_mut().host.window_backdrop_request.take(), Some(WindowBackdrop::Mica));
    assert_eq!(rt.core_mut().host.window_transparent_request.take(), Some(true));
    assert_eq!(rt.core_mut().host.window_opacity.take().map(|r| r.target), Some(0.75));
    assert_eq!(rt.core_mut().host.window_resize_anchor.take(), Some(ResizeAnchor::Center));
    assert!(rt.core_mut().host.window_size_limits.take().is_some());
    assert_eq!(rt.core_mut().host.window_aspect_ratio.take(), Some(Some((16.0, 9.0))));
    assert_eq!(rt.core_mut().host.window_keep_awake.take(), Some(true));
    assert_eq!(rt.core_mut().host.window_inhibit_shortcuts.take(), Some(true));
    assert_eq!(
        rt.core_mut().host.represented_file.take_change().cloned(),
        Some(Some(PathBuf::from("/tmp/doc.rs")))
    );
    assert_eq!(rt.core_mut().host.document_edited.take_change().copied(), Some(true));
    assert_eq!(rt.core_mut().host.confirm_leave.take_change().copied(), Some(true));
    let frame = rt.core_mut().host.window_frame.take().expect("forwarded window_frame");
    assert_eq!(frame.size, Some((640.0, 480.0)));
    assert!(frame.center);
    assert!(!frame.animate, "tx.instant() inside popup stays instant on parent");
    assert_eq!(rt.take_titlebar_action(), Some(TitlebarAction::Drag));
    assert!(rt.core_mut().take_urgent_frame());

    // Focused popup key handler (ForwardInput path).
    rt.update(|_, tx| tx.focus("key_item", true));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.core_mut().host.window_title.take_change(), Some("from-key"));
    assert_eq!(rt.take_full_screen_request(), Some(FullScreenRequest::Set(false)));
    assert!(rt.take_toggle_maximized());
    assert!(rt.core().host.minimize.field());
    rt.ignore_minimize("test");
    let pending = rt.core_mut().take_frame_captures();
    assert_eq!(pending.len(), 1);
    rt.core_mut().answer_frame_capture(pending[0].id, Err(CaptureError::WindowClosed));
    settle(&mut rt);
    assert_eq!(rt.state.captures.last(), Some(&Err(CaptureError::WindowClosed)));

    // Same-handler `tx.close_window()` closes only the popup and still forwards window requests.
    rt.state.host.simulate_click_key(id, "close_and_ask").expect("click close_and_ask");
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.take_shell_request(), None, "close_window stays scoped to the popup");
    assert_eq!(rt.core_mut().host.window_title.take_change(), Some("after-close"));
    assert_eq!(rt.take_full_screen_request(), Some(FullScreenRequest::Set(true)));
    let pending = rt.core_mut().take_frame_captures();
    assert_eq!(pending.len(), 1);
    rt.core_mut().answer_frame_capture(pending[0].id, Err(CaptureError::DeviceLost));
    settle(&mut rt);
    assert_eq!(rt.state.captures.last(), Some(&Err(CaptureError::DeviceLost)));
}

#[test]
fn shared_window_popup_host_forwards_window_requests_to_owning_window() {
    use crate::el::FullScreenRequest;
    use crate::CaptureError;

    #[derive(Default)]
    struct Multi {
        hosts: [PopupHost; 2],
        popup: Option<PopupId>,
        captures: Vec<Result<(), CaptureError>>,
    }

    fn view(_: &Multi, _: &mut Cx<Multi>) -> El {
        el().w_full().h_full()
    }

    fn sec_popup(_: &Multi, _: &mut Cx<Multi>) -> El {
        col().w_full().h_full().child(btn("go", |s: &mut Multi, tx| {
            tx.set_title("second-title");
            tx.set_full_screen(true);
            tx.toggle_maximized();
            tx.minimize();
            tx.capture_frame(|s: &mut Multi, res, _| {
                s.captures.push(res.map(|_| ()));
            });
            if let Some(id) = s.popup.take() {
                s.hosts[1].dismiss(id, PopupDismissReason::Programmatic);
            }
        }))
    }

    let mut app = App::new(AppSpec::new("first", (400.0, 400.0), Multi::default, view))
        .popup_host(|s| &mut s.hosts[0]);
    let _second = app.shared_window(
        SharedWindowSpec::new("second", "Second", (400.0, 400.0), view)
            .popup_host(|s| &mut s.hosts[1]),
    );
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);
    rt.with_window("second", settle).expect("second window");

    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.hosts[1].open_shared(&popup_spec(), sec_popup) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    rt.with_window("second", |w| {
        settle(w);
        let id = w.state.popup.expect("popup id");
        w.state.hosts[1].simulate_click_key(id, "go").expect("click go");
        settle(w);
        assert!(!w.state.hosts[1].has_live_popups());
        assert_eq!(w.core_mut().host.window_title.take_change(), Some("second-title"));
        assert_eq!(w.take_full_screen_request(), Some(FullScreenRequest::Set(true)));
        assert!(w.take_toggle_maximized());
        assert!(w.core().host.minimize.field());
        w.ignore_minimize("test");
        let pending = w.core_mut().take_frame_captures();
        assert_eq!(pending.len(), 1);
        w.core_mut().answer_frame_capture(pending[0].id, Err(CaptureError::WindowClosed));
        settle(w);
    })
    .expect("second window");
    assert_eq!(rt.state.captures, vec![Err(CaptureError::WindowClosed)]);
    assert_eq!(rt.core_mut().host.window_title.take_change(), None);
    assert!(!rt.core().has_pending_frame_captures());
    assert!(!rt.core().host.minimize.latched());
}

#[test]
fn shared_popup_parent_close_answers_unflushed_frame_callbacks() {
    use crate::{CaptureError, PresentedOutcome};

    #[derive(Default)]
    struct CloseState {
        host: PopupHost,
        popup: Option<PopupId>,
        captures: Vec<Result<(), CaptureError>>,
        presented: Vec<PresentedOutcome>,
    }

    fn view(_: &CloseState, _: &mut Cx<CloseState>) -> El {
        el().w_full().h_full()
    }

    fn popup(_: &CloseState, _: &mut Cx<CloseState>) -> El {
        col().w_full().h_full().child(btn("snap", |_: &mut CloseState, tx| {
            tx.capture_frame(|s: &mut CloseState, res, _| s.captures.push(res.map(|_| ())));
            tx.after_presented(|s: &mut CloseState, out, _| s.presented.push(out));
        }))
    }

    let app = App::new(AppSpec::new("main", (400.0, 400.0), CloseState::default, view))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((400.0, 400.0), Env::default());
    settle(&mut rt);

    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.host.open_shared(&popup_spec(), popup) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    settle(&mut rt);
    let id = rt.state.popup.expect("popup id");

    // Drive the click via `poll_shared` so captured requests sit in `pending_requests` unflushed.
    rt.state.host.simulate_click_key(id, "snap").expect("click snap");
    let _ = PopupHost::poll_shared(&mut rt.state, |s| &mut s.host);
    assert!(!rt.core().has_pending_frame_captures());

    rt.with_scoped_driver(|core, app| core.close_shared_popups(app));
    assert_eq!(rt.state.captures, vec![Err(CaptureError::WindowClosed)]);
    assert_eq!(rt.state.presented, vec![PresentedOutcome::Discarded]);
}
